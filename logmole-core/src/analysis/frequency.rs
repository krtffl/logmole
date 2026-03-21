//! Error frequency counting per template and per time bucket.

use std::collections::HashMap;

use chrono::{DateTime, Utc};

use crate::record::Level;

/// Tracks frequency of log events by template and time bucket.
pub struct FrequencyTracker {
    /// Count per template ID.
    template_counts: HashMap<u32, u64>,
    /// Count per level.
    level_counts: HashMap<Level, u64>,
    /// Count per time bucket (bucket key = timestamp truncated to bucket_seconds).
    time_buckets: HashMap<i64, u64>,
    /// Error count per time bucket (level >= Warn).
    error_buckets: HashMap<i64, u64>,
    /// Bucket size in seconds.
    bucket_seconds: i64,
    /// Total lines processed.
    total: u64,
}

impl FrequencyTracker {
    /// Create a new frequency tracker.
    /// `bucket_seconds`: size of each time bucket (e.g., 300 for 5-minute buckets).
    pub fn new(bucket_seconds: i64) -> Self {
        Self {
            template_counts: HashMap::new(),
            level_counts: HashMap::new(),
            time_buckets: HashMap::new(),
            error_buckets: HashMap::new(),
            bucket_seconds,
            total: 0,
        }
    }

    /// Record a log event.
    pub fn record(
        &mut self,
        template_id: u32,
        level: Option<Level>,
        timestamp: Option<DateTime<Utc>>,
    ) {
        self.total += 1;

        if template_id > 0 {
            *self.template_counts.entry(template_id).or_insert(0) += 1;
        }

        if let Some(level) = level {
            *self.level_counts.entry(level).or_insert(0) += 1;
        }

        if let Some(ts) = timestamp {
            let bucket = ts.timestamp() / self.bucket_seconds;
            *self.time_buckets.entry(bucket).or_insert(0) += 1;

            if level.is_some_and(|l| l >= Level::Warn) {
                *self.error_buckets.entry(bucket).or_insert(0) += 1;
            }
        }
    }

    /// Get template counts sorted by count (descending).
    pub fn top_templates(&self, n: usize) -> Vec<(u32, u64)> {
        let mut counts: Vec<(u32, u64)> =
            self.template_counts.iter().map(|(&k, &v)| (k, v)).collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1));
        counts.truncate(n);
        counts
    }

    /// Get level counts.
    pub fn level_counts(&self) -> &HashMap<Level, u64> {
        &self.level_counts
    }

    /// Get error rates per time bucket (for anomaly detection).
    pub fn error_rates(&self) -> Vec<(i64, f64)> {
        let mut rates: Vec<(i64, f64)> = self
            .time_buckets
            .iter()
            .map(|(&bucket, &total)| {
                let errors = self.error_buckets.get(&bucket).copied().unwrap_or(0);
                let rate = if total > 0 {
                    errors as f64 / total as f64
                } else {
                    0.0
                };
                (bucket, rate)
            })
            .collect();
        rates.sort_by_key(|&(bucket, _)| bucket);
        rates
    }

    /// Get per-template frequency over time (for frequency deviation detection).
    pub fn template_frequency_per_bucket(&self) -> &HashMap<u32, u64> {
        &self.template_counts
    }

    /// Total events tracked.
    pub fn total(&self) -> u64 {
        self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn track_template_frequencies() {
        let mut tracker = FrequencyTracker::new(300);

        tracker.record(1, Some(Level::Info), None);
        tracker.record(1, Some(Level::Info), None);
        tracker.record(2, Some(Level::Error), None);

        let top = tracker.top_templates(10);
        assert_eq!(top[0], (1, 2));
        assert_eq!(top[1], (2, 1));
    }

    #[test]
    fn track_level_counts() {
        let mut tracker = FrequencyTracker::new(300);

        tracker.record(1, Some(Level::Info), None);
        tracker.record(2, Some(Level::Error), None);
        tracker.record(3, Some(Level::Error), None);

        assert_eq!(tracker.level_counts().get(&Level::Info), Some(&1));
        assert_eq!(tracker.level_counts().get(&Level::Error), Some(&2));
    }

    #[test]
    fn track_error_rates_per_bucket() {
        let mut tracker = FrequencyTracker::new(300); // 5-min buckets

        let ts1 = Utc.with_ymd_and_hms(2026, 3, 20, 10, 0, 0).unwrap();
        let ts2 = Utc.with_ymd_and_hms(2026, 3, 20, 10, 1, 0).unwrap();
        let ts3 = Utc.with_ymd_and_hms(2026, 3, 20, 10, 2, 0).unwrap();

        tracker.record(1, Some(Level::Info), Some(ts1));
        tracker.record(2, Some(Level::Error), Some(ts2));
        tracker.record(3, Some(Level::Info), Some(ts3));

        let rates = tracker.error_rates();
        assert_eq!(rates.len(), 1); // All in same 5-min bucket
        assert!((rates[0].1 - 1.0 / 3.0).abs() < 0.01);
    }
}
