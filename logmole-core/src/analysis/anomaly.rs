//! Anomaly detection: error rate spikes, novel patterns, frequency deviations.
//!
//! Three detection methods, each producing an independent score (0.0-1.0).
//! Final anomaly score = max(individual_scores).

/// Result of anomaly detection for a single log line.
#[derive(Debug, Clone)]
pub struct AnomalyResult {
    /// Combined anomaly score (0.0 = normal, 1.0 = highly anomalous).
    pub score: f64,
    /// Reasons why this line was flagged.
    pub reasons: Vec<AnomalyReason>,
}

impl AnomalyResult {
    /// Create a result with no anomalies.
    pub fn normal() -> Self {
        Self {
            score: 0.0,
            reasons: Vec::new(),
        }
    }

    /// Whether this result exceeds the given threshold.
    pub fn is_anomalous(&self, threshold: f64) -> bool {
        self.score >= threshold
    }
}

/// A specific anomaly reason with its individual score.
#[derive(Debug, Clone)]
pub struct AnomalyReason {
    pub kind: AnomalyKind,
    pub score: f64,
    pub description: String,
}

/// Types of anomalies detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnomalyKind {
    /// Error rate exceeded z-score threshold in the current time window.
    ErrorRateSpike,
    /// A log template not seen during the baseline period.
    NovelPattern,
    /// A template's frequency deviated significantly from baseline.
    FrequencyDeviation,
}

impl std::fmt::Display for AnomalyKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ErrorRateSpike => write!(f, "error rate spike"),
            Self::NovelPattern => write!(f, "novel pattern"),
            Self::FrequencyDeviation => write!(f, "frequency deviation"),
        }
    }
}

/// Anomaly detector that processes a stream of log events.
pub struct AnomalyDetector {
    /// Z-score threshold for error rate spikes (default: 3.0).
    z_threshold: f64,
    /// Baseline ratio — first N% of lines build the baseline (default: 0.8).
    baseline_ratio: f64,
    /// Minimum lines before anomaly detection activates.
    min_lines: u64,
    /// Baseline template ID threshold (templates seen during baseline).
    baseline_max_template_id: Option<u32>,
    /// Rolling error rate statistics.
    error_rate_stats: RollingStats,
    /// Per-template baseline frequency (count during baseline).
    template_baseline: std::collections::HashMap<u32, u64>,
    /// Per-template frequency during detection phase.
    template_detection: std::collections::HashMap<u32, u64>,
    /// Total lines processed.
    total_lines: u64,
    /// Lines in baseline phase.
    baseline_lines: u64,
    /// Whether baseline phase is complete.
    baseline_complete: bool,
    /// Estimated total lines (for baseline split).
    estimated_total: u64,
}

impl AnomalyDetector {
    pub fn new(z_threshold: f64, baseline_ratio: f64, min_lines: u64) -> Self {
        Self {
            z_threshold,
            baseline_ratio,
            min_lines,
            baseline_max_template_id: None,
            error_rate_stats: RollingStats::new(),
            template_baseline: std::collections::HashMap::new(),
            template_detection: std::collections::HashMap::new(),
            total_lines: 0,
            baseline_lines: 0,
            baseline_complete: false,
            estimated_total: 0,
        }
    }

    pub fn default_params() -> Self {
        Self::new(3.0, 0.8, 100)
    }

    /// Set the estimated total number of lines (for baseline split calculation).
    pub fn set_estimated_total(&mut self, total: u64) {
        self.estimated_total = total;
    }

    /// Process a log event and return its anomaly result.
    ///
    /// Arguments:
    /// - `template_id`: from DrainTree::process()
    /// - `is_error`: whether this line has level >= Warn
    /// - `error_rate`: current error rate in the time window
    pub fn process(
        &mut self,
        template_id: u32,
        _is_error: bool,
        error_rate: Option<f64>,
    ) -> AnomalyResult {
        self.total_lines += 1;

        // Check if we're still in baseline phase
        if !self.baseline_complete {
            let baseline_threshold = (self.estimated_total as f64 * self.baseline_ratio) as u64;
            if self.total_lines <= baseline_threshold || self.total_lines < self.min_lines {
                // Still in baseline — collect statistics
                self.baseline_lines += 1;
                if let Some(rate) = error_rate {
                    self.error_rate_stats.push(rate);
                }
                if template_id > 0 {
                    *self.template_baseline.entry(template_id).or_insert(0) += 1;
                }
                return AnomalyResult::normal();
            }
            // Transition to detection phase
            self.baseline_complete = true;
            self.baseline_max_template_id =
                Some(self.template_baseline.keys().max().copied().unwrap_or(0));
        }

        // Detection phase
        let mut reasons = Vec::new();

        // 1. Error rate spike detection
        if let Some(rate) = error_rate {
            if let Some(z) = self.error_rate_stats.z_score(rate)
                && z > self.z_threshold
            {
                let score = (z / (self.z_threshold * 2.0)).min(1.0);
                reasons.push(AnomalyReason {
                    kind: AnomalyKind::ErrorRateSpike,
                    score,
                    description: format!("error rate spike (z={z:.1})"),
                });
            }
            // Keep updating rolling stats
            self.error_rate_stats.push(rate);
        }

        // 2. Novel pattern detection
        if template_id > 0
            && let Some(baseline_max) = self.baseline_max_template_id
        {
            if template_id > baseline_max {
                // Count occurrences of this novel template
                let novel_count = self.template_detection.entry(template_id).or_insert(0);
                *novel_count += 1;

                // Only flag if seen >= 3 times (avoid one-off noise)
                if *novel_count >= 3 {
                    reasons.push(AnomalyReason {
                        kind: AnomalyKind::NovelPattern,
                        score: 0.8,
                        description: format!(
                            "novel pattern (not in baseline, seen {} times)",
                            *novel_count
                        ),
                    });
                }
            } else {
                *self.template_detection.entry(template_id).or_insert(0) += 1;
            }
        }

        // 3. Frequency deviation
        if template_id > 0
            && self.baseline_lines > 0
            && let Some(&baseline_count) = self.template_baseline.get(&template_id)
        {
            let detection_count = self
                .template_detection
                .get(&template_id)
                .copied()
                .unwrap_or(0);

            // Compare rate: baseline_rate vs detection_rate
            let baseline_rate = baseline_count as f64 / self.baseline_lines as f64;
            let detection_lines = self.total_lines - self.baseline_lines;
            if detection_lines > 10 {
                let detection_rate = detection_count as f64 / detection_lines as f64;

                // Simple ratio-based deviation
                if baseline_rate > 0.0 {
                    let ratio = detection_rate / baseline_rate;
                    if !(0.33..=3.0).contains(&ratio) {
                        let score = if ratio > 3.0 {
                            ((ratio - 3.0) / 7.0).min(1.0) // 3x-10x → 0.0-1.0
                        } else {
                            ((1.0 / ratio - 3.0) / 7.0).min(1.0)
                        };
                        let direction = if ratio > 1.0 { "increase" } else { "decrease" };
                        reasons.push(AnomalyReason {
                            kind: AnomalyKind::FrequencyDeviation,
                            score,
                            description: format!("frequency {direction} ({ratio:.1}x baseline)"),
                        });
                    }
                }
            }
        }

        // Final score = max of individual scores
        let score = reasons.iter().map(|r| r.score).fold(0.0_f64, f64::max);

        AnomalyResult { score, reasons }
    }

    /// Whether the detector has completed its baseline phase.
    pub fn is_baseline_complete(&self) -> bool {
        self.baseline_complete
    }
}

/// Rolling statistics for z-score computation using Welford's online algorithm.
/// O(1) per push and per z-score query — no stored values, constant memory.
struct RollingStats {
    count: u64,
    mean: f64,
    m2: f64,
}

impl RollingStats {
    fn new() -> Self {
        Self {
            count: 0,
            mean: 0.0,
            m2: 0.0,
        }
    }

    fn push(&mut self, value: f64) {
        self.count += 1;
        let delta = value - self.mean;
        self.mean += delta / self.count as f64;
        let delta2 = value - self.mean;
        self.m2 += delta * delta2;
    }

    /// Compute z-score of a value against the collected baseline.
    fn z_score(&self, value: f64) -> Option<f64> {
        if self.count < 2 {
            return None;
        }

        let variance = self.m2 / self.count as f64;
        let stddev = variance.sqrt();

        if stddev < 1e-10 {
            // All baseline values nearly identical.
            // Any meaningful deviation is anomalous.
            if (value - self.mean).abs() > 1e-10 {
                return Some((value - self.mean).signum() * 10.0);
            }
            return Some(0.0);
        }

        Some((value - self.mean) / stddev)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_lines_score_zero() {
        let mut detector = AnomalyDetector::default_params();
        detector.set_estimated_total(200);

        // Baseline phase (first 80% = 160 lines)
        for i in 0..160 {
            let result = detector.process(1, false, Some(0.01));
            assert_eq!(result.score, 0.0, "baseline line {i} should be normal");
        }
    }

    #[test]
    fn error_rate_spike_detected() {
        let mut detector = AnomalyDetector::new(3.0, 0.8, 10);
        detector.set_estimated_total(100);

        // Baseline: 80 lines with low error rate
        for _ in 0..80 {
            detector.process(1, false, Some(0.01));
        }

        // Detection: spike to high error rate
        let result = detector.process(1, true, Some(0.95));
        assert!(result.score > 0.0, "error rate spike should be detected");
        assert!(
            result
                .reasons
                .iter()
                .any(|r| r.kind == AnomalyKind::ErrorRateSpike)
        );
    }

    #[test]
    fn novel_pattern_detected() {
        let mut detector = AnomalyDetector::new(3.0, 0.8, 10);
        detector.set_estimated_total(100);

        // Baseline: templates 1 and 2
        for _ in 0..80 {
            detector.process(1, false, None);
        }

        // Detection: novel template 5 (seen 3+ times to pass threshold)
        detector.process(5, false, None);
        detector.process(5, false, None);
        let result = detector.process(5, false, None);

        assert!(
            result.score > 0.0,
            "novel pattern should be detected after 3 occurrences"
        );
        assert!(
            result
                .reasons
                .iter()
                .any(|r| r.kind == AnomalyKind::NovelPattern)
        );
    }

    #[test]
    fn novel_pattern_not_flagged_below_threshold() {
        let mut detector = AnomalyDetector::new(3.0, 0.8, 10);
        detector.set_estimated_total(100);

        for _ in 0..80 {
            detector.process(1, false, None);
        }

        // Novel template seen only once — should NOT be flagged
        let result = detector.process(5, false, None);
        assert_eq!(result.score, 0.0, "single novel occurrence should not flag");
    }

    #[test]
    fn too_few_lines_skips_detection() {
        let mut detector = AnomalyDetector::new(3.0, 0.8, 100);
        detector.set_estimated_total(50); // Below min_lines

        for _ in 0..50 {
            let result = detector.process(1, false, Some(0.5));
            assert_eq!(result.score, 0.0);
        }
    }

    #[test]
    fn rolling_stats_z_score() {
        let mut stats = RollingStats::new();
        for v in [1.0, 2.0, 3.0, 4.0, 5.0] {
            stats.push(v);
        }

        // Mean = 3.0, stddev ≈ 1.41
        let z = stats.z_score(10.0).unwrap();
        assert!(z > 3.0, "z-score of 10 against [1,2,3,4,5] should be > 3");

        let z_normal = stats.z_score(3.0).unwrap();
        assert!(z_normal.abs() < 0.1, "z-score of mean value should be ≈ 0");
    }

    #[test]
    fn anomaly_result_threshold() {
        let result = AnomalyResult {
            score: 0.7,
            reasons: vec![],
        };
        assert!(result.is_anomalous(0.5));
        assert!(!result.is_anomalous(0.8));
    }
}
