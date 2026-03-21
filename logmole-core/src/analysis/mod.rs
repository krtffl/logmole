//! Analysis module: template extraction, frequency counting, percentiles, anomaly detection.
//!
//! These modules work together in the processing pipeline:
//! 1. `drain` extracts log templates (recurring patterns)
//! 2. `frequency` counts events per template, level, and time bucket
//! 3. `percentile` tracks latency distribution
//! 4. `anomaly` detects spikes, novel patterns, and frequency deviations

pub mod anomaly;
pub mod drain;
pub mod frequency;
pub mod percentile;

pub use anomaly::{AnomalyDetector, AnomalyKind, AnomalyResult};
pub use drain::DrainTree;
pub use frequency::FrequencyTracker;
pub use percentile::PercentileTracker;
