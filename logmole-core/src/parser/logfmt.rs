//! logfmt log format parser.
//!
//! Parses lines in logfmt format: `key=value key2="quoted value" key3=123`
//! See <https://brandur.org/logfmt> for the format specification.

use std::collections::HashMap;

use chrono::{DateTime, Utc};

use crate::record::{Format, LogRecord, Value};

use super::LogParser;

/// Parser for logfmt-formatted log lines.
pub struct LogfmtParser;

impl LogParser for LogfmtParser {
    fn format(&self) -> Format {
        Format::Logfmt
    }

    fn parse_line<'a>(&self, line: &'a str, line_number: u64) -> Option<LogRecord<'a>> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }

        let pairs = parse_logfmt(trimmed);
        if pairs.is_empty() {
            return None;
        }

        // Need at least 2 key=value pairs to be considered logfmt
        // (a single pair could be anything)
        if pairs.len() < 2 {
            return None;
        }

        let mut timestamp = None;
        let mut level = None;
        let mut message: Option<&'a str> = None;
        let mut fields = HashMap::new();

        for (key, val) in &pairs {
            match *key {
                "timestamp" | "time" | "ts" | "t" | "@timestamp" | "datetime" | "date" => {
                    if timestamp.is_none() {
                        timestamp = parse_timestamp(val);
                    }
                }
                "level" | "severity" | "loglevel" | "log_level" | "lvl" => {
                    if level.is_none() {
                        level = super::json::parse_level(val);
                    }
                }
                "message" | "msg" | "log" | "text" | "body" => {
                    if message.is_none() {
                        message = Some(*val);
                    }
                }
                _ => {
                    let value = parse_value(val);
                    fields.insert(*key, value);
                }
            }
        }

        Some(LogRecord {
            raw: line.as_bytes(),
            timestamp,
            level,
            message,
            fields,
            format: Format::Logfmt,
            line_number,
        })
    }
}

/// Parse a logfmt line into key-value pairs.
/// Returns slices into the original line (zero-copy).
fn parse_logfmt(line: &str) -> Vec<(&str, &str)> {
    let mut pairs = Vec::new();
    let mut remaining = line;

    while !remaining.is_empty() {
        // Skip leading whitespace
        remaining = remaining.trim_start();
        if remaining.is_empty() {
            break;
        }

        // Find the key (up to '=')
        let eq_pos = match remaining.find('=') {
            Some(p) => p,
            None => break, // No more key=value pairs
        };

        let key = &remaining[..eq_pos];
        if key.is_empty() || key.contains(' ') {
            break; // Invalid key
        }

        remaining = &remaining[eq_pos + 1..];

        // Parse the value
        if remaining.starts_with('"') {
            // Quoted value
            remaining = &remaining[1..]; // skip opening quote
            match find_closing_quote(remaining) {
                Some(end) => {
                    let val = &remaining[..end];
                    pairs.push((key, val));
                    remaining = &remaining[end + 1..]; // skip closing quote
                }
                None => {
                    // Unterminated quote — take rest of line
                    pairs.push((key, remaining));
                    break;
                }
            }
        } else {
            // Unquoted value — up to next space or end of line
            let end = remaining.find(' ').unwrap_or(remaining.len());
            let val = &remaining[..end];
            pairs.push((key, val));
            remaining = &remaining[end..];
        }
    }

    pairs
}

/// Find the closing quote, handling escaped quotes.
fn find_closing_quote(s: &str) -> Option<usize> {
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some(i),
            '\\' => {
                chars.next(); // skip escaped char
            }
            _ => {}
        }
    }
    None
}

fn parse_timestamp(s: &str) -> Option<DateTime<Utc>> {
    // Try ISO 8601 / RFC 3339
    if let Ok(dt) = s.parse::<DateTime<Utc>>() {
        return Some(dt);
    }
    // Try common formats
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f") {
        return Some(dt.and_utc());
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S") {
        return Some(dt.and_utc());
    }
    // Try unix epoch
    if let Ok(secs) = s.parse::<i64>() {
        let dt = if secs > 1_000_000_000_000 {
            DateTime::from_timestamp_millis(secs)
        } else {
            DateTime::from_timestamp(secs, 0)
        };
        return dt;
    }
    None
}

/// Parse a logfmt value into a typed `Value`.
/// Tries int, then float, then bool, then falls back to string.
fn parse_value<'a>(s: &'a str) -> Value<'a> {
    if let Ok(i) = s.parse::<i64>() {
        return Value::Int(i);
    }
    if let Ok(f) = s.parse::<f64>() {
        // Only use float if it has a decimal point (avoid int→float coercion)
        if s.contains('.') {
            return Value::Float(f);
        }
    }
    match s {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        "null" | "nil" | "" => Value::Null,
        _ => Value::Str(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Level;

    #[test]
    fn parse_basic_logfmt() {
        let parser = LogfmtParser;
        let line = r#"time=2026-03-20T10:00:00Z level=info msg="request completed" status=200 latency_ms=42.5"#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.format, Format::Logfmt);
        assert!(record.timestamp.is_some());
        assert_eq!(record.level, Some(Level::Info));
        assert_eq!(record.message, Some("request completed"));
        assert_eq!(record.fields.get("status"), Some(&Value::Int(200)));
        assert_eq!(record.fields.get("latency_ms"), Some(&Value::Float(42.5)));
    }

    #[test]
    fn parse_logfmt_unquoted_message() {
        let parser = LogfmtParser;
        let line = "level=error msg=timeout duration=30s";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.level, Some(Level::Error));
        assert_eq!(record.message, Some("timeout"));
        assert_eq!(record.fields.get("duration"), Some(&Value::Str("30s")));
    }

    #[test]
    fn parse_logfmt_boolean_and_null() {
        let parser = LogfmtParser;
        let line = "level=info msg=test cached=true retry=false value=null";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.fields.get("cached"), Some(&Value::Bool(true)));
        assert_eq!(record.fields.get("retry"), Some(&Value::Bool(false)));
        assert_eq!(record.fields.get("value"), Some(&Value::Null));
    }

    #[test]
    fn reject_non_logfmt() {
        let parser = LogfmtParser;
        assert!(parser.parse_line("", 1).is_none());
        assert!(parser.parse_line("just a plain text line", 1).is_none());
        assert!(parser.parse_line(r#"{"json":"object"}"#, 1).is_none());
    }

    #[test]
    fn reject_single_pair() {
        let parser = LogfmtParser;
        // A single key=value is ambiguous — could be anything
        assert!(parser.parse_line("key=value", 1).is_none());
    }

    #[test]
    fn parse_logfmt_with_escaped_quotes() {
        let parser = LogfmtParser;
        let line = r#"level=info msg="said \"hello\"" count=1"#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.message, Some(r#"said \"hello\""#));
    }

    #[test]
    fn detect_score_for_logfmt_lines() {
        let parser = LogfmtParser;
        let lines = vec![
            "time=2026-03-20T10:00:00Z level=info msg=ok",
            "time=2026-03-20T10:00:01Z level=error msg=fail",
            "plain text line",
        ];
        let score = parser.detect_score(&lines);
        assert!((score - 2.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn parse_logfmt_pairs() {
        let pairs = parse_logfmt("key1=val1 key2=\"quoted val\" key3=123");
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs[0], ("key1", "val1"));
        assert_eq!(pairs[1], ("key2", "quoted val"));
        assert_eq!(pairs[2], ("key3", "123"));
    }
}
