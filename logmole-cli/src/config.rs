//! TOML configuration loading for custom log formats.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;
use tracing::debug;

use logmole_core::parser::custom::CustomFormatConfig;

/// Top-level configuration file structure.
#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)] // Fields used in Weeks 3-4 (query DSL, anomaly detection)
pub struct Config {
    /// User-defined custom log format patterns.
    #[serde(default)]
    pub custom_formats: Vec<CustomFormatConfig>,

    /// Anomaly detection tuning.
    #[serde(default)]
    pub anomaly: AnomalyConfig,

    /// Drain algorithm tuning.
    #[serde(default)]
    pub drain: DrainConfig,

    /// Output preferences.
    #[serde(default)]
    pub output: OutputConfig,
}

/// Anomaly detection configuration.
#[derive(Debug, Deserialize)]
#[allow(dead_code)] // Used in Week 4 (anomaly detection)
pub struct AnomalyConfig {
    /// Z-score threshold for error rate spike detection.
    #[serde(default = "default_z_threshold")]
    pub z_threshold: f64,

    /// Sliding window duration for spike detection (e.g., "5m").
    #[serde(default = "default_window")]
    pub window: String,

    /// Minimum lines before anomaly detection activates.
    #[serde(default = "default_min_lines")]
    pub min_lines: u64,

    /// Baseline ratio — first N% of file used as baseline.
    #[serde(default = "default_baseline_ratio")]
    pub baseline_ratio: f64,
}

impl Default for AnomalyConfig {
    fn default() -> Self {
        Self {
            z_threshold: default_z_threshold(),
            window: default_window(),
            min_lines: default_min_lines(),
            baseline_ratio: default_baseline_ratio(),
        }
    }
}

fn default_z_threshold() -> f64 {
    3.0
}
fn default_window() -> String {
    "5m".to_string()
}
fn default_min_lines() -> u64 {
    100
}
fn default_baseline_ratio() -> f64 {
    0.8
}

/// Drain algorithm configuration.
#[derive(Debug, Deserialize)]
#[allow(dead_code)] // Used in Week 4 (pattern analysis)
pub struct DrainConfig {
    /// Tree depth.
    #[serde(default = "default_depth")]
    pub depth: usize,

    /// Token similarity threshold (Jaccard).
    #[serde(default = "default_similarity")]
    pub similarity_threshold: f64,

    /// Maximum number of clusters.
    #[serde(default = "default_max_clusters")]
    pub max_clusters: usize,
}

impl Default for DrainConfig {
    fn default() -> Self {
        Self {
            depth: default_depth(),
            similarity_threshold: default_similarity(),
            max_clusters: default_max_clusters(),
        }
    }
}

fn default_depth() -> usize {
    4
}
fn default_similarity() -> f64 {
    0.5
}
fn default_max_clusters() -> usize {
    1000
}

/// Output display preferences.
#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)] // Used when output customization is wired
pub struct OutputConfig {
    /// Fields to always include in human output.
    #[serde(default)]
    pub fields: Vec<String>,

    /// Timestamp display format (strftime).
    #[serde(default)]
    pub timestamp_display: Option<String>,

    /// Color mode: "auto", "always", "never".
    #[serde(default = "default_color")]
    pub color: String,
}

fn default_color() -> String {
    "auto".to_string()
}

/// Load configuration from a path, or try default locations.
/// Returns `Config::default()` if no config file is found.
pub fn load_config(explicit_path: Option<&Path>) -> Result<Config> {
    if let Some(path) = explicit_path {
        debug!(path = %path.display(), "loading config from explicit path");
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("config file not found: {}", path.display()))?;
        let config: Config = toml::from_str(&content)
            .with_context(|| format!("invalid TOML in {}", path.display()))?;
        return Ok(config);
    }

    // Try default locations
    let candidates = default_config_paths();
    for path in &candidates {
        if path.exists() {
            debug!(path = %path.display(), "loading config from default location");
            let content = std::fs::read_to_string(path)
                .with_context(|| format!("cannot read config: {}", path.display()))?;
            let config: Config = toml::from_str(&content)
                .with_context(|| format!("invalid TOML in {}", path.display()))?;
            return Ok(config);
        }
    }

    debug!("no config file found, using defaults");
    Ok(Config::default())
}

fn default_config_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();

    // $XDG_CONFIG_HOME/logmole/logmole.toml
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        paths.push(PathBuf::from(xdg).join("logmole/logmole.toml"));
    }

    // ~/.config/logmole/logmole.toml
    if let Some(home) = dirs_home() {
        paths.push(home.join(".config/logmole/logmole.toml"));
    }

    // ./logmole.toml (current directory)
    paths.push(PathBuf::from("logmole.toml"));

    paths
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var("HOME").ok().map(PathBuf::from)
}
