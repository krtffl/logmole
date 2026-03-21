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

/// Write a single parsed record as a JSON object.
pub fn write_json<W: Write>(w: &mut W, record: &LogRecord<'_>) -> Result<()> {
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
        let json_val = value_to_json(val);
        obj.insert((*key).to_string(), json_val);
    }

    obj.insert(
        "_format".into(),
        serde_json::Value::String(record.format.as_str().to_string()),
    );
    obj.insert(
        "_line".into(),
        serde_json::Value::Number(record.line_number.into()),
    );

    serde_json::to_writer(&mut *w, &obj)?;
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
