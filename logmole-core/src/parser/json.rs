//! JSON log format parser.
//!
//! Parses JSON log lines (one JSON object per line). Extracts timestamp, level,
//! and message from common field names, and puts everything else into `fields`.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde_json::Value as JsonValue;

use crate::record::{Format, Level, LogRecord, Value};

use super::LogParser;

/// Parser for JSON-formatted log lines (one JSON object per line).
pub struct JsonParser;

impl LogParser for JsonParser {
    fn format(&self) -> Format {
        Format::Json
    }

    fn parse_line<'a>(&self, line: &'a str, line_number: u64) -> Option<LogRecord<'a>> {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            return None;
        }

        let obj: serde_json::Map<String, JsonValue> = serde_json::from_str(trimmed).ok()?;

        let timestamp = extract_timestamp(&obj);
        let level = extract_level(&obj);
        let message_key = extract_message_key(&obj);

        let mut fields = HashMap::new();
        extract_fields(line, &obj, &mut fields);

        // Find the message as a slice of the original line for zero-copy
        let message_ref = message_key.and_then(|key| find_string_in_line(line, &obj, key));

        Some(LogRecord {
            raw: line.as_bytes(),
            timestamp,
            level,
            message: message_ref,
            fields,
            format: Format::Json,
            line_number,
        })
    }
}

/// Common timestamp field names in JSON logs.
const TIMESTAMP_KEYS: &[&str] = &[
    "timestamp",
    "time",
    "ts",
    "@timestamp",
    "datetime",
    "date",
    "t",
];

/// Common level field names in JSON logs.
const LEVEL_KEYS: &[&str] = &["level", "severity", "loglevel", "log_level", "lvl"];

/// Common message field names in JSON logs.
const MESSAGE_KEYS: &[&str] = &["message", "msg", "log", "text", "body"];

fn extract_timestamp(obj: &serde_json::Map<String, JsonValue>) -> Option<DateTime<Utc>> {
    for key in TIMESTAMP_KEYS {
        if let Some(val) = obj.get(*key) {
            match val {
                JsonValue::String(s) => {
                    if let Ok(dt) = s.parse::<DateTime<Utc>>() {
                        return Some(dt);
                    }
                    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f")
                    {
                        return Some(dt.and_utc());
                    }
                    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S") {
                        return Some(dt.and_utc());
                    }
                }
                JsonValue::Number(n) => {
                    if let Some(secs) = n.as_i64() {
                        let dt = if secs > 1_000_000_000_000 {
                            DateTime::from_timestamp_millis(secs)
                        } else {
                            DateTime::from_timestamp(secs, 0)
                        };
                        if let Some(dt) = dt {
                            return Some(dt);
                        }
                    }
                    if let Some(secs) = n.as_f64() {
                        let whole = secs as i64;
                        let nanos = ((secs - whole as f64) * 1_000_000_000.0) as u32;
                        if let Some(dt) = DateTime::from_timestamp(whole, nanos) {
                            return Some(dt);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn extract_level(obj: &serde_json::Map<String, JsonValue>) -> Option<Level> {
    for key in LEVEL_KEYS {
        if let Some(JsonValue::String(s)) = obj.get(*key) {
            return parse_level(s);
        }
    }
    None
}

pub fn parse_level(s: &str) -> Option<Level> {
    match s.to_lowercase().as_str() {
        "trace" | "trc" => Some(Level::Trace),
        "debug" | "dbg" => Some(Level::Debug),
        "info" | "inf" | "information" => Some(Level::Info),
        "warn" | "warning" | "wrn" => Some(Level::Warn),
        "error" | "err" => Some(Level::Error),
        "fatal" | "critical" | "crit" | "ftl" | "panic" | "emerg" | "emergency" => {
            Some(Level::Fatal)
        }
        _ => None,
    }
}

fn extract_message_key(obj: &serde_json::Map<String, JsonValue>) -> Option<&'static str> {
    for key in MESSAGE_KEYS {
        if let Some(JsonValue::String(_)) = obj.get(*key) {
            return Some(key);
        }
    }
    None
}

/// Find a JSON string value in the original line to get a zero-copy reference.
fn find_string_in_line<'a>(
    line: &'a str,
    obj: &serde_json::Map<String, JsonValue>,
    key: &str,
) -> Option<&'a str> {
    if let Some(JsonValue::String(val)) = obj.get(key) {
        let search = format!("\"{key}\"");
        if let Some(key_pos) = line.find(&search) {
            let after_key = &line[key_pos + search.len()..];
            let after_colon = after_key.trim_start().strip_prefix(':')?;
            let after_space = after_colon.trim_start().strip_prefix('"')?;
            let end = find_unescaped_quote(after_space)?;
            let slice = &after_space[..end];
            if slice == val.as_str() {
                return Some(slice);
            }
        }
    }
    None
}

fn find_unescaped_quote(s: &str) -> Option<usize> {
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some(i),
            '\\' => {
                chars.next();
            }
            _ => {}
        }
    }
    None
}

fn extract_fields<'a>(
    line: &'a str,
    obj: &serde_json::Map<String, JsonValue>,
    fields: &mut HashMap<&'a str, Value<'a>>,
) {
    for (key, val) in obj {
        if TIMESTAMP_KEYS.contains(&key.as_str())
            || LEVEL_KEYS.contains(&key.as_str())
            || MESSAGE_KEYS.contains(&key.as_str())
        {
            continue;
        }

        let key_ref = match find_key_in_line(line, key) {
            Some(k) => k,
            None => continue,
        };

        let value = match val {
            JsonValue::String(_) => match find_string_in_line(line, obj, key) {
                Some(slice) => Value::Str(slice),
                None => continue,
            },
            JsonValue::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Value::Int(i)
                } else if let Some(f) = n.as_f64() {
                    Value::Float(f)
                } else {
                    continue;
                }
            }
            JsonValue::Bool(b) => Value::Bool(*b),
            JsonValue::Null => Value::Null,
            _ => continue,
        };

        fields.insert(key_ref, value);
    }
}

fn find_key_in_line<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let search = format!("\"{key}\"");
    let pos = line.find(&search)?;
    Some(&line[pos + 1..pos + 1 + key.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_basic_json_log() {
        let parser = JsonParser;
        let line = r#"{"timestamp":"2026-03-20T10:00:00Z","level":"info","message":"request completed","status":200}"#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.format, Format::Json);
        assert_eq!(record.line_number, 1);
        assert!(record.timestamp.is_some());
        assert_eq!(record.level, Some(Level::Info));
        assert_eq!(record.message, Some("request completed"));
        assert_eq!(record.fields.get("status"), Some(&Value::Int(200)));
    }

    #[test]
    fn parse_json_with_unix_timestamp() {
        let parser = JsonParser;
        let line = r#"{"ts":1711958400,"level":"error","msg":"connection failed"}"#;

        let record = parser.parse_line(line, 5).expect("should parse");

        assert!(record.timestamp.is_some());
        assert_eq!(record.level, Some(Level::Error));
        assert_eq!(record.message, Some("connection failed"));
    }

    #[test]
    fn parse_json_with_millisecond_timestamp() {
        let parser = JsonParser;
        let line = r#"{"timestamp":1711958400000,"level":"warn","message":"high latency"}"#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert!(record.timestamp.is_some());
        assert_eq!(record.level, Some(Level::Warn));
    }

    #[test]
    fn parse_json_with_varied_level_names() {
        let parser = JsonParser;

        for (level_str, expected) in [
            ("trace", Level::Trace),
            ("DEBUG", Level::Debug),
            ("Information", Level::Info),
            ("WARNING", Level::Warn),
            ("error", Level::Error),
            ("FATAL", Level::Fatal),
            ("critical", Level::Fatal),
            ("PANIC", Level::Fatal),
        ] {
            let line = format!(r#"{{"level":"{level_str}","message":"test"}}"#);
            let record = parser
                .parse_line(&line, 1)
                .unwrap_or_else(|| panic!("should parse level: {level_str}"));
            assert_eq!(
                record.level,
                Some(expected),
                "failed for level string: {level_str}"
            );
        }
    }

    #[test]
    fn reject_non_json() {
        let parser = JsonParser;
        assert!(parser.parse_line("not json at all", 1).is_none());
        assert!(parser.parse_line("", 1).is_none());
        assert!(parser.parse_line("[1,2,3]", 1).is_none());
    }

    #[test]
    fn parse_json_without_known_fields() {
        let parser = JsonParser;
        let line = r#"{"custom_field":"value","count":42}"#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert!(record.timestamp.is_none());
        assert!(record.level.is_none());
        assert!(record.message.is_none());
        assert_eq!(
            record.fields.get("custom_field"),
            Some(&Value::Str("value"))
        );
        assert_eq!(record.fields.get("count"), Some(&Value::Int(42)));
    }

    #[test]
    fn detect_score_for_json_lines() {
        let parser = JsonParser;
        let lines = vec![
            r#"{"level":"info","message":"ok"}"#,
            r#"{"level":"error","message":"fail"}"#,
            "not json",
        ];
        let score = parser.detect_score(&lines);
        assert!((score - 2.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn parse_json_with_boolean_and_null_fields() {
        let parser = JsonParser;
        let line = r#"{"message":"test","enabled":true,"data":null}"#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.fields.get("enabled"), Some(&Value::Bool(true)));
        assert_eq!(record.fields.get("data"), Some(&Value::Null));
    }

    #[test]
    fn parse_json_with_float_field() {
        let parser = JsonParser;
        let line = r#"{"message":"test","latency_ms":42.5}"#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.fields.get("latency_ms"), Some(&Value::Float(42.5)));
    }
}
