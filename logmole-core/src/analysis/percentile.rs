//! Latency percentile distribution using hdrhistogram.
//!
//! Auto-detects numeric fields named latency, duration, response_time, elapsed,
//! latency_ms, duration_ms and reports p50, p90, p95, p99, max.

use hdrhistogram::Histogram;

use crate::record::{LogRecord, Value};

/// Well-known field names that represent latency/duration values.
const LATENCY_FIELDS: &[&str] = &[
    "latency",
    "duration",
    "response_time",
    "elapsed",
    "latency_ms",
    "duration_ms",
    "request_time",
    "upstream_response_time",
];

/// Tracks latency percentiles using an HDR histogram.
pub struct PercentileTracker {
    histogram: Histogram<u64>,
    count: u64,
    field_name: Option<String>,
}

impl PercentileTracker {
    /// Create a new percentile tracker.
    /// Range: 1 to 3,600,000 ms (1ms to 1 hour) with 3 significant digits.
    pub fn new() -> Self {
        Self {
            histogram: Histogram::new_with_bounds(1, 3_600_000, 3)
                .expect("valid histogram parameters"),
            count: 0,
            field_name: None,
        }
    }

    /// Try to extract a latency value from a log record and record it.
    /// Returns the field name and value if found.
    pub fn record_from(&mut self, record: &LogRecord<'_>) -> Option<(String, f64)> {
        for &field_name in LATENCY_FIELDS {
            if let Some(value) = record.fields.get(field_name) {
                let ms = match value {
                    Value::Int(i) => *i as f64,
                    Value::Float(f) => *f,
                    Value::Str(s) => s.parse::<f64>().ok()?,
                    _ => continue,
                };

                if ms > 0.0 && ms < 3_600_000.0 {
                    let _ = self.histogram.record(ms as u64);
                    self.count += 1;
                    if self.field_name.is_none() {
                        self.field_name = Some(field_name.to_string());
                    }
                    return Some((field_name.to_string(), ms));
                }
            }
        }
        None
    }

    /// Get percentile results. Returns None if no values were recorded.
    pub fn results(&self) -> Option<PercentileResults> {
        if self.count == 0 {
            return None;
        }

        Some(PercentileResults {
            field_name: self.field_name.clone().unwrap_or_else(|| "latency".into()),
            count: self.count,
            p50: self.histogram.value_at_quantile(0.50),
            p90: self.histogram.value_at_quantile(0.90),
            p95: self.histogram.value_at_quantile(0.95),
            p99: self.histogram.value_at_quantile(0.99),
            max: self.histogram.max(),
        })
    }
}

impl Default for PercentileTracker {
    fn default() -> Self {
        Self::new()
    }
}

/// Percentile computation results.
#[derive(Debug, Clone)]
pub struct PercentileResults {
    pub field_name: String,
    pub count: u64,
    pub p50: u64,
    pub p90: u64,
    pub p95: u64,
    pub p99: u64,
    pub max: u64,
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use chrono::Utc;

    use super::*;
    use crate::record::{Format, LogRecord, Value};

    fn make_record_with_latency(field: &str, value: i64) -> LogRecord<'_> {
        let mut fields = HashMap::new();
        fields.insert(field, Value::Int(value));
        LogRecord {
            raw: b"",
            timestamp: Some(Utc::now()),
            level: None,
            message: None,
            fields,
            format: Format::Json,
            line_number: 1,
        }
    }

    #[test]
    fn track_latency_percentiles() {
        let mut tracker = PercentileTracker::new();

        for ms in [10, 20, 30, 40, 50, 100, 200, 500, 1000, 5000] {
            let record = make_record_with_latency("latency_ms", ms);
            tracker.record_from(&record);
        }

        let results = tracker.results().expect("should have results");
        assert_eq!(results.count, 10);
        assert_eq!(results.field_name, "latency_ms");
        assert!(results.p50 <= 100); // Median should be around 50ms
        assert!(results.p99 >= 1000); // p99 should catch the 5000ms outlier
        // HDR histogram rounds to significant digits — allow small deviation
        assert!(
            (results.max as i64 - 5000).unsigned_abs() <= 10,
            "max should be ~5000, got {}",
            results.max
        );
    }

    #[test]
    fn no_latency_field_returns_none() {
        let mut tracker = PercentileTracker::new();
        let record = LogRecord {
            raw: b"",
            timestamp: None,
            level: None,
            message: None,
            fields: HashMap::new(),
            format: Format::Json,
            line_number: 1,
        };
        assert!(tracker.record_from(&record).is_none());
        assert!(tracker.results().is_none());
    }

    #[test]
    fn auto_detects_latency_fields() {
        let mut tracker = PercentileTracker::new();

        for field in ["latency", "duration", "response_time", "elapsed"] {
            let record = make_record_with_latency(field, 100);
            assert!(tracker.record_from(&record).is_some());
        }
    }
}
