//! Output formatting: human (colored terminal), JSON, and CSV.

use std::io::Write;

use anyhow::Result;
use owo_colors::OwoColorize;

use logmole_core::record::{Format, Level, LogRecord, Value};

/// Statistics collected during processing.
pub struct ProcessingStats {
    pub file_name: String,
    pub file_size: usize,
    pub total_lines: u64,
    pub parsed_lines: u64,
    pub failed_lines: u64,
    pub format: Format,
    pub elapsed: std::time::Duration,
}

/// Write a single parsed record in human-readable format.
pub fn write_human<W: Write>(w: &mut W, record: &LogRecord<'_>) -> Result<()> {
    // Timestamp
    if let Some(ts) = &record.timestamp {
        write!(w, "{} ", ts.format("%Y-%m-%d %H:%M:%S").dimmed())?;
    }

    // Level with color
    if let Some(level) = &record.level {
        write_colored_level(w, *level)?;
        write!(w, " ")?;
    }

    // Message
    if let Some(msg) = record.message {
        write!(w, "{msg}")?;
    }

    // Extra fields (compact)
    let field_count = record.fields.len();
    if field_count > 0 {
        write!(w, " ")?;
        let mut first = true;
        for (key, val) in &record.fields {
            if !first {
                write!(w, " ")?;
            }
            write!(w, "{}={}", key.dimmed(), val)?;
            first = false;
        }
    }

    writeln!(w)?;
    Ok(())
}

/// Write CSV header.
pub fn write_csv_header<W: Write>(w: &mut W) -> Result<()> {
    let mut wtr = csv::WriterBuilder::new().has_headers(false).from_writer(w);
    wtr.write_record(["line", "timestamp", "level", "message", "format", "fields"])?;
    wtr.flush()?;
    Ok(())
}

/// Write a single parsed record as a CSV row.
pub fn write_csv<W: Write>(w: &mut W, record: &LogRecord<'_>) -> Result<()> {
    let mut wtr = csv::WriterBuilder::new().has_headers(false).from_writer(w);
    wtr.write_record([
        &record.line_number.to_string(),
        &record
            .timestamp
            .map(|ts| ts.to_rfc3339())
            .unwrap_or_default(),
        record.level.map(|l| l.as_str()).unwrap_or(""),
        record.message.unwrap_or(""),
        record.format.as_str(),
        &fields_to_string(&record.fields),
    ])?;
    wtr.flush()?;
    Ok(())
}

/// Write processing summary in human format.
pub fn write_summary<W: Write>(w: &mut W, stats: &ProcessingStats) -> Result<()> {
    writeln!(w)?;
    writeln!(w, "{}", "── Summary ──".bold())?;
    writeln!(
        w,
        "  File: {} ({}, {} lines)",
        stats.file_name.bold(),
        format_bytes(stats.file_size),
        stats.total_lines,
    )?;
    writeln!(
        w,
        "  Format: {} (auto-detected)",
        stats.format.as_str().cyan()
    )?;
    writeln!(w, "  Processed in: {:.1}s", stats.elapsed.as_secs_f64())?;
    writeln!(
        w,
        "  Parsed: {} / {} ({} failed, {:.1}% success)",
        stats.parsed_lines,
        stats.total_lines,
        stats.failed_lines,
        if stats.total_lines > 0 {
            stats.parsed_lines as f64 / stats.total_lines as f64 * 100.0
        } else {
            100.0
        }
    )?;
    writeln!(w)?;
    Ok(())
}

/// Write a parse error line in human format.
pub fn write_parse_error<W: Write>(
    w: &mut W,
    line_number: u64,
    error: &logmole_core::LogmoleError,
) -> Result<()> {
    writeln!(
        w,
        "{} line {}: {}",
        "PARSE ERROR".red().bold(),
        line_number,
        error
    )?;
    Ok(())
}

fn write_colored_level<W: Write>(w: &mut W, level: Level) -> Result<()> {
    match level {
        Level::Trace => write!(w, "{}", "TRC".dimmed())?,
        Level::Debug => write!(w, "{}", "DBG".blue())?,
        Level::Info => write!(w, "{}", "INF".green())?,
        Level::Warn => write!(w, "{}", "WRN".yellow())?,
        Level::Error => write!(w, "{}", "ERR".red())?,
        Level::Fatal => write!(w, "{}", "FTL".red().bold())?,
    }
    Ok(())
}

fn value_to_json(val: &Value<'_>) -> serde_json::Value {
    match val {
        Value::Str(s) => serde_json::Value::String((*s).to_string()),
        Value::Int(i) => serde_json::Value::Number((*i).into()),
        Value::Float(f) => serde_json::Number::from_f64(*f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Null => serde_json::Value::Null,
    }
}

fn fields_to_string(fields: &std::collections::HashMap<&str, Value<'_>>) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Write a log record with anomaly markers in human format.
pub fn write_anomaly_human<W: Write>(
    w: &mut W,
    record: &LogRecord<'_>,
    anomaly: &logmole_core::analysis::AnomalyResult,
) -> Result<()> {
    // Anomaly marker
    write!(
        w,
        "{} ",
        format!("[ANOMALY {:.2}]", anomaly.score).red().bold()
    )?;

    // Standard record output
    if let Some(ts) = &record.timestamp {
        write!(w, "{} ", ts.format("%Y-%m-%d %H:%M:%S").dimmed())?;
    }
    if let Some(level) = &record.level {
        write_colored_level(w, *level)?;
        write!(w, " ")?;
    }
    if let Some(msg) = record.message {
        write!(w, "{msg}")?;
    }

    // Anomaly reasons
    for reason in &anomaly.reasons {
        write!(w, " {}", format!("({})", reason.description).yellow())?;
    }

    writeln!(w)?;
    Ok(())
}

/// Write a JSON record with anomaly data included.
pub fn write_json_with_anomaly<W: Write>(
    w: &mut W,
    record: &LogRecord<'_>,
    anomaly: &logmole_core::analysis::AnomalyResult,
) -> Result<()> {
    let mut obj = serde_json::Map::new();

    if let Some(ts) = &record.timestamp {
        obj.insert(
            "timestamp".into(),
            serde_json::Value::String(ts.to_rfc3339()),
        );
    }
    if let Some(level) = &record.level {
        obj.insert(
            "level".into(),
            serde_json::Value::String(level.as_str().to_string()),
        );
    }
    if let Some(msg) = record.message {
        obj.insert("message".into(), serde_json::Value::String(msg.to_string()));
    }

    for (key, val) in &record.fields {
        obj.insert((*key).to_string(), value_to_json(val));
    }

    obj.insert(
        "_format".into(),
        serde_json::Value::String(record.format.as_str().to_string()),
    );
    obj.insert(
        "_line".into(),
        serde_json::Value::Number(record.line_number.into()),
    );

    if anomaly.score > 0.0 {
        obj.insert(
            "_anomaly_score".into(),
            serde_json::Number::from_f64(anomaly.score)
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null),
        );
        let reasons: Vec<serde_json::Value> = anomaly
            .reasons
            .iter()
            .map(|r| serde_json::Value::String(r.description.clone()))
            .collect();
        obj.insert("_anomaly_reasons".into(), serde_json::Value::Array(reasons));
    }

    serde_json::to_writer(&mut *w, &obj)?;
    writeln!(w)?;
    Ok(())
}

/// Write analysis summary: top patterns, level counts, latency percentiles, anomaly count.
pub fn write_analysis_summary<W: Write>(
    w: &mut W,
    drain: &logmole_core::analysis::DrainTree,
    freq: &logmole_core::analysis::FrequencyTracker,
    percentiles: &logmole_core::analysis::PercentileTracker,
    anomaly_count: u64,
    top_n: usize,
) -> Result<()> {
    // Top patterns
    let top_templates = freq.top_templates(top_n);
    if !top_templates.is_empty() {
        writeln!(w, "{}", "── Top Patterns ──".bold())?;
        for (i, (template_id, count)) in top_templates.iter().enumerate() {
            let pattern = drain
                .get_template(*template_id)
                .map(|t| t.pattern())
                .unwrap_or_else(|| "<unknown>".to_string());
            let pct = if freq.total() > 0 {
                *count as f64 / freq.total() as f64 * 100.0
            } else {
                0.0
            };
            writeln!(
                w,
                "  {}. {} ({}, {:.1}%)",
                i + 1,
                pattern.cyan(),
                count,
                pct
            )?;
        }
        writeln!(w)?;
    }

    // Level distribution
    let levels = freq.level_counts();
    if !levels.is_empty() {
        writeln!(w, "{}", "── Level Distribution ──".bold())?;
        for level in [
            Level::Fatal,
            Level::Error,
            Level::Warn,
            Level::Info,
            Level::Debug,
            Level::Trace,
        ] {
            if let Some(&count) = levels.get(&level) {
                let pct = if freq.total() > 0 {
                    count as f64 / freq.total() as f64 * 100.0
                } else {
                    0.0
                };
                write!(w, "  ")?;
                write_colored_level(w, level)?;
                writeln!(w, " {count} ({pct:.1}%)")?;
            }
        }
        writeln!(w)?;
    }

    // Latency percentiles
    if let Some(results) = percentiles.results() {
        writeln!(w, "{}", "── Latency Percentiles ──".bold())?;
        writeln!(
            w,
            "  Field: {} ({} samples)",
            results.field_name.cyan(),
            results.count
        )?;
        writeln!(
            w,
            "  p50: {}ms  p90: {}ms  p95: {}ms  p99: {}ms  max: {}ms",
            results.p50, results.p90, results.p95, results.p99, results.max
        )?;
        writeln!(w)?;
    }

    // Anomaly summary
    if anomaly_count > 0 {
        writeln!(
            w,
            "{} {} anomalies detected",
            "──".bold(),
            anomaly_count.to_string().red().bold()
        )?;
        writeln!(w)?;
    }

    Ok(())
}

fn format_bytes(bytes: usize) -> String {
    const KB: usize = 1024;
    const MB: usize = KB * 1024;
    const GB: usize = MB * 1024;

    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}
