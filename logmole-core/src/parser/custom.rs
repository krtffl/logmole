//! Custom log format parser driven by TOML configuration.
//!
//! Users define custom formats via regex patterns with named capture groups.
//! See the config example in the tech spec for the TOML schema.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use regex::Regex;
use serde::Deserialize;

use crate::record::{Format, LogRecord, Value};

use super::LogParser;

/// A user-defined custom format loaded from TOML config.
#[derive(Debug, Deserialize)]
pub struct CustomFormatConfig {
    pub name: String,
    pub pattern: String,
    #[serde(default)]
    pub timestamp_format: Option<String>,
    #[serde(default)]
    pub field_map: HashMap<String, String>,
}

/// Parser for a single custom format.
pub struct CustomParser {
    #[allow(dead_code)]
    name: String,
    regex: Regex,
    timestamp_format: Option<String>,
    /// Field names leaked to 'static so they can be used as HashMap keys
    /// in LogRecord<'a>. Created once at parser construction, never freed.
    field_names: Vec<&'static str>,
}

impl CustomParser {
    /// Create a custom parser from a config entry.
    /// Returns an error if the regex pattern is invalid.
    pub fn from_config(config: &CustomFormatConfig) -> Result<Self, regex::Error> {
        let regex = Regex::new(&config.pattern)?;
        let field_names: Vec<&'static str> = regex
            .capture_names()
            .flatten()
            .filter(|n| !matches!(*n, "timestamp" | "level" | "message"))
            .map(|n| -> &'static str { Box::leak(n.to_string().into_boxed_str()) })
            .collect();
        Ok(Self {
            name: config.name.clone(),
            regex,
            timestamp_format: config.timestamp_format.clone(),
            field_names,
        })
    }
}

impl LogParser for CustomParser {
    fn format(&self) -> Format {
        Format::PlainText
    }

    fn parse_line<'a>(&self, line: &'a str, line_number: u64) -> Option<LogRecord<'a>> {
        let caps = self.regex.captures(line)?;

        let timestamp = caps
            .name("timestamp")
            .and_then(|m| parse_custom_timestamp(m.as_str(), self.timestamp_format.as_deref()));

        let level = caps
            .name("level")
            .and_then(|m| super::json::parse_level(m.as_str()));

        let message = caps.name("message").map(|m| m.as_str());

        let mut fields = HashMap::new();

        for &name in &self.field_names {
            if let Some(m) = caps.name(name) {
                let val = m.as_str();
                let value = if let Ok(i) = val.parse::<i64>() {
                    Value::Int(i)
                } else if val.contains('.') {
                    val.parse::<f64>()
                        .map_or_else(|_| Value::Str(val), Value::Float)
                } else {
                    Value::Str(val)
                };
                fields.insert(name, value);
            }
        }

        Some(LogRecord {
            raw: line.as_bytes(),
            timestamp,
            level,
            message,
            fields,
            format: Format::PlainText,
            line_number,
        })
    }
}

fn parse_custom_timestamp(s: &str, fmt: Option<&str>) -> Option<DateTime<Utc>> {
    if let Some(fmt) = fmt
        && let Ok(dt) = NaiveDateTime::parse_from_str(s, fmt)
    {
        return Some(dt.and_utc());
    }
    if let Ok(dt) = s.parse::<DateTime<Utc>>() {
        return Some(dt);
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f") {
        return Some(dt.and_utc());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Level;

    #[test]
    fn parse_custom_format() {
        let config = CustomFormatConfig {
            name: "myapp".into(),
            pattern: r"(?P<timestamp>\S+)\s+\[(?P<level>\w+)\]\s+(?P<message>.*)".into(),
            timestamp_format: Some("%Y-%m-%dT%H:%M:%S%.fZ".into()),
            field_map: HashMap::new(),
        };

        let parser = CustomParser::from_config(&config).expect("valid regex");
        let line = "2026-03-20T10:15:30.000Z [error] something went wrong";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert!(record.timestamp.is_some());
        assert_eq!(record.level, Some(Level::Error));
        assert_eq!(record.message, Some("something went wrong"));
    }

    #[test]
    fn parse_custom_with_extra_fields() {
        let config = CustomFormatConfig {
            name: "haproxy".into(),
            pattern: r"(?P<client_ip>\S+):(?P<port>\d+)\s+(?P<status>\d+)\s+(?P<message>.*)".into(),
            timestamp_format: None,
            field_map: HashMap::new(),
        };

        let parser = CustomParser::from_config(&config).expect("valid regex");
        let line = "10.0.0.1:8080 200 request completed";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(
            record.fields.get("client_ip"),
            Some(&Value::Str("10.0.0.1"))
        );
        assert_eq!(record.fields.get("port"), Some(&Value::Int(8080)));
        assert_eq!(record.fields.get("status"), Some(&Value::Int(200)));
        assert_eq!(record.message, Some("request completed"));
    }

    #[test]
    fn invalid_regex_returns_error() {
        let config = CustomFormatConfig {
            name: "bad".into(),
            pattern: r"(?P<unclosed".into(),
            timestamp_format: None,
            field_map: HashMap::new(),
        };

        assert!(CustomParser::from_config(&config).is_err());
    }
}
