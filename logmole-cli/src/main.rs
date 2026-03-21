//! logmole CLI entry point.

mod config;
mod input;
mod output;

use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, ValueEnum};
use tracing::{debug, warn};

use logmole_core::ParserRegistry;
use logmole_core::record::Format;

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

fn main() -> ExitCode {
    let cli = Cli::parse();

    // Initialize tracing (to stderr, not stdout)
    if !cli.quiet {
        let filter = match cli.verbose {
            0 => "warn",
            1 => "info",
            2 => "debug",
            _ => "trace",
        };
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(io::stderr)
            .init();
    }

    debug!(?cli, "parsed arguments");

    match run(&cli) {
        Ok(exit_code) => exit_code,
        Err(e) => {
            // Handle broken pipe gracefully
            if let Some(io_err) = e.downcast_ref::<io::Error>()
                && io_err.kind() == io::ErrorKind::BrokenPipe
            {
                return ExitCode::SUCCESS;
            }
            eprintln!("logmole: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: &Cli) -> Result<ExitCode> {
    if cli.files.is_empty() {
        anyhow::bail!("no input files specified. Use `-` for stdin.");
    }

    // Load config
    let _config = config::load_config(cli.config.as_deref())?;

    // Resolve format override
    let forced_format = cli
        .input_format
        .as_deref()
        .map(|s| {
            s.parse::<Format>()
                .map_err(|e| anyhow::anyhow!("invalid format: {e}"))
        })
        .transpose()?;

    // Determine output format
    let out_format = cli.output_format.clone().unwrap_or_else(|| {
        if io::stdout().is_terminal() {
            OutputFormat::Human
        } else {
            OutputFormat::Json
        }
    });

    // Compile query filter
    let query_filter = cli
        .r#where
        .as_deref()
        .map(logmole_core::query::compile_query)
        .transpose()
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    // Parse time filters
    let time_filter = parse_time_filter(cli)?;

    // Resolve input sources
    let inputs = input::resolve_inputs(&cli.files)?;

    if inputs.is_empty() {
        anyhow::bail!("no input files resolved");
    }

    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    // Write CSV header once
    if matches!(out_format, OutputFormat::Csv) {
        output::write_csv_header(&mut out)?;
    }

    let ctx = ProcessContext {
        registry: &ParserRegistry::new(),
        forced_format,
        out_format: &out_format,
        query_filter: query_filter.as_ref(),
        time_filter: time_filter.as_ref(),
    };
    let mut any_success = false;

    for source in &inputs {
        match process_source(cli, source, &ctx, &mut out) {
            Ok(true) => any_success = true,
            Ok(false) => {} // No matches in this file
            Err(e) => {
                warn!(file = source.name(), error = %e, "failed to process");
                eprintln!("logmole: {}: {e}", source.name());
            }
        }
    }

    out.flush()?;

    if cli.r#where.is_some() && !any_success {
        return Ok(ExitCode::from(1)); // No matches found
    }

    Ok(ExitCode::SUCCESS)
}

/// A time range filter for --last, --since, --until.
struct TimeFilter {
    since: Option<chrono::DateTime<chrono::Utc>>,
    until: Option<chrono::DateTime<chrono::Utc>>,
}

impl TimeFilter {
    fn matches(&self, record: &logmole_core::LogRecord<'_>) -> bool {
        let ts = match record.timestamp {
            Some(ts) => ts,
            None => return true, // Records without timestamps pass through
        };
        if let Some(since) = self.since
            && ts < since
        {
            return false;
        }
        if let Some(until) = self.until
            && ts > until
        {
            return false;
        }
        true
    }
}

fn parse_time_filter(cli: &Cli) -> Result<Option<TimeFilter>> {
    let now = chrono::Utc::now();

    if let Some(last) = &cli.last {
        let duration = parse_duration_str(last)?;
        return Ok(Some(TimeFilter {
            since: Some(now - duration),
            until: None,
        }));
    }

    let since = cli.since.as_deref().map(parse_datetime).transpose()?;
    let until = cli.until.as_deref().map(parse_datetime).transpose()?;

    if since.is_some() || until.is_some() {
        Ok(Some(TimeFilter { since, until }))
    } else {
        Ok(None)
    }
}

fn parse_duration_str(s: &str) -> Result<chrono::Duration> {
    let tokens = logmole_core::query::lexer::tokenize(s)
        .map_err(|e| anyhow::anyhow!("invalid duration: {e}"))?;
    match tokens.first().map(|t| &t.token) {
        Some(logmole_core::query::lexer::Token::DurationLit(ms)) => {
            Ok(chrono::Duration::milliseconds(*ms))
        }
        _ => anyhow::bail!("invalid duration: {s}. Expected format: 1h, 30m, 2d, 1h30m, 500ms"),
    }
}

fn parse_datetime(s: &str) -> Result<chrono::DateTime<chrono::Utc>> {
    // Try ISO 8601 / RFC 3339
    if let Ok(dt) = s.parse::<chrono::DateTime<chrono::Utc>>() {
        return Ok(dt);
    }
    // Try common formats
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return Ok(dt.and_utc());
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M") {
        return Ok(dt.and_utc());
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Ok(d.and_hms_opt(0, 0, 0).expect("valid midnight").and_utc());
    }
    anyhow::bail!(
        "invalid datetime: {s}. Expected: ISO 8601, 'YYYY-MM-DD HH:MM:SS', or 'YYYY-MM-DD'"
    )
}

/// Parameters for processing a single input source.
struct ProcessContext<'a> {
    registry: &'a ParserRegistry,
    forced_format: Option<Format>,
    out_format: &'a OutputFormat,
    query_filter: Option<&'a logmole_core::query::QueryFilter>,
    time_filter: Option<&'a TimeFilter>,
}

fn process_source<W: Write>(
    cli: &Cli,
    source: &input::InputSource,
    ctx: &ProcessContext<'_>,
    out: &mut W,
) -> Result<bool> {
    let start = std::time::Instant::now();

    if source.is_empty() {
        if !cli.quiet {
            eprintln!("logmole: empty file: {}", source.name());
        }
        return Ok(false);
    }

    let content = source.as_str_lossy();
    let lines: Vec<&str> = content.lines().collect();
    let total_lines = lines.len() as u64;

    // Detect format
    let format = ctx.forced_format.unwrap_or_else(|| {
        let sample: Vec<&str> = lines
            .iter()
            .take(logmole_core::detect::SAMPLE_SIZE)
            .copied()
            .collect();
        ctx.registry.detect(&sample)
    });

    if format == Format::PlainText && !cli.quiet {
        warn!(
            file = source.name(),
            "format detection failed — no structured parser matched. Falling back to plain text."
        );
    }

    debug!(
        file = source.name(),
        format = format.as_str(),
        lines = total_lines,
        "processing"
    );

    // Initialize analysis pipeline
    let mut drain = logmole_core::analysis::DrainTree::default_params();
    let mut freq = logmole_core::analysis::FrequencyTracker::new(300); // 5-min buckets
    let mut percentiles = logmole_core::analysis::PercentileTracker::new();
    let mut anomaly_detector = logmole_core::analysis::AnomalyDetector::default_params();
    anomaly_detector.set_estimated_total(total_lines);

    let run_anomaly = !cli.no_anomaly && total_lines >= 100;

    let mut parsed_count = 0u64;
    let mut failed_count = 0u64;
    let mut matched = false;
    let mut anomaly_count = 0u64;

    let limit = if cli.limit > 0 {
        cli.limit as usize
    } else {
        usize::MAX
    };

    // Running error rate for anomaly detection (per 5-min bucket)
    let mut bucket_total = 0u64;
    let mut bucket_errors = 0u64;
    let mut current_bucket: Option<i64> = None;

    for (i, line) in lines.iter().enumerate().take(limit) {
        let line_number = i as u64 + 1;

        if line.trim().is_empty() {
            continue;
        }

        match ctx.registry.parse_line(line, format, line_number) {
            Ok(record) => {
                parsed_count += 1;

                // Apply time filter
                if let Some(tf) = ctx.time_filter
                    && !tf.matches(&record)
                {
                    continue;
                }

                // Apply query filter
                if let Some(qf) = ctx.query_filter
                    && !qf(&record)
                {
                    continue;
                }

                // Feed to analysis pipeline
                let template_id = record.message.map(|msg| drain.process(msg)).unwrap_or(0);

                freq.record(template_id, record.level, record.timestamp);
                percentiles.record_from(&record);

                // Compute running error rate for current bucket
                let is_error = record
                    .level
                    .is_some_and(|l| l >= logmole_core::record::Level::Warn);
                let error_rate = if let Some(ts) = record.timestamp {
                    let bucket = ts.timestamp() / 300;
                    if current_bucket != Some(bucket) {
                        // New bucket — reset counters
                        bucket_total = 0;
                        bucket_errors = 0;
                        current_bucket = Some(bucket);
                    }
                    bucket_total += 1;
                    if is_error {
                        bucket_errors += 1;
                    }
                    Some(bucket_errors as f64 / bucket_total as f64)
                } else {
                    None
                };

                // Anomaly detection
                let anomaly_result = if run_anomaly {
                    anomaly_detector.process(template_id, is_error, error_rate)
                } else {
                    logmole_core::analysis::AnomalyResult::normal()
                };

                if anomaly_result.is_anomalous(cli.anomaly_threshold) {
                    anomaly_count += 1;
                }

                // Output (with anomaly marker for human format)
                match ctx.out_format {
                    OutputFormat::Human => {
                        if anomaly_result.is_anomalous(cli.anomaly_threshold) {
                            output::write_anomaly_human(out, &record, &anomaly_result)?;
                        } else {
                            output::write_human(out, &record)?;
                        }
                    }
                    OutputFormat::Json => {
                        output::write_json_with_anomaly(out, &record, &anomaly_result)?;
                    }
                    OutputFormat::Csv => output::write_csv(out, &record)?,
                }

                matched = true;
            }
            Err(e) => {
                failed_count += 1;
                if cli.verbose >= 2 {
                    output::write_parse_error(out, line_number, &e)?;
                }
            }
        }
    }

    // Print summary if requested
    if cli.summary && !cli.quiet {
        let stats = output::ProcessingStats {
            file_name: source.name().to_string(),
            file_size: source.len(),
            total_lines,
            parsed_lines: parsed_count,
            failed_lines: failed_count,
            format,
            elapsed: start.elapsed(),
        };
        output::write_summary(&mut io::stderr(), &stats)?;
        output::write_analysis_summary(
            &mut io::stderr(),
            &drain,
            &freq,
            &percentiles,
            anomaly_count,
            cli.top,
        )?;
    }

    if failed_count > 0 && !cli.quiet {
        eprintln!(
            "logmole: {}: {} of {} lines failed to parse ({:.1}%)",
            source.name(),
            failed_count,
            total_lines,
            failed_count as f64 / total_lines as f64 * 100.0
        );
    }

    Ok(matched)
}
