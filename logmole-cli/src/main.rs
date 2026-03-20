//! logmole CLI entry point.

use anyhow::Result;
use clap::{Parser, ValueEnum};
use std::path::PathBuf;

/// Fast, format-agnostic CLI log analyzer with built-in anomaly detection.
#[derive(Parser, Debug)]
#[command(name = "logmole", version, about, long_about = None)]
pub struct Cli {
    /// Log files or glob patterns to analyze. Use `-` for stdin.
    pub files: Vec<String>,

    /// Filter expression (query DSL).
    #[arg(long, short = 'w')]
    pub r#where: Option<String>,

    /// Show pattern summary instead of individual lines.
    #[arg(long, short = 's')]
    pub summary: bool,

    /// Show only lines with anomaly score above this threshold (0.0-1.0).
    #[arg(long, default_value = "0.5")]
    pub anomaly_threshold: f64,

    /// Disable anomaly detection entirely (faster for pure filtering).
    #[arg(long)]
    pub no_anomaly: bool,

    /// Filter to logs from the last duration (e.g., '1h', '30m', '2d').
    #[arg(long)]
    pub last: Option<String>,

    /// Filter to logs since this timestamp (ISO 8601 or 'YYYY-MM-DD HH:MM').
    #[arg(long)]
    pub since: Option<String>,

    /// Filter to logs until this timestamp.
    #[arg(long)]
    pub until: Option<String>,

    /// Force a specific log format instead of auto-detecting.
    #[arg(long = "input-format", short = 'f')]
    pub input_format: Option<String>,

    /// Output format. Default: human (TTY) or json (piped).
    #[arg(long = "format", short = 'F')]
    pub output_format: Option<OutputFormat>,

    /// Number of top patterns to show in summary mode.
    #[arg(long, default_value = "10")]
    pub top: usize,

    /// Path to custom format configuration file (TOML).
    #[arg(long, short = 'c')]
    pub config: Option<PathBuf>,

    /// Increase verbosity (-v = info, -vv = debug, -vvv = trace).
    #[arg(long, short = 'v', action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Suppress all output except errors.
    #[arg(long, short = 'q')]
    pub quiet: bool,

    /// Maximum number of lines to process (0 = unlimited).
    #[arg(long, default_value = "0")]
    pub limit: u64,
}

#[derive(ValueEnum, Clone, Debug)]
pub enum OutputFormat {
    Human,
    Json,
    Csv,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Initialize tracing based on verbosity
    let filter = match cli.verbose {
        0 => "warn",
        1 => "info",
        2 => "debug",
        _ => "trace",
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    tracing::debug!(?cli, "parsed arguments");

    if cli.files.is_empty() {
        anyhow::bail!("no input files specified. Use `-` for stdin.");
    }

    todo!("Implement main processing pipeline")
}
