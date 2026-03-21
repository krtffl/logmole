//! Apache combined log format parser.
//!
//! Format: `IP - user [DD/Mon/YYYY:HH:MM:SS +ZONE] "METHOD /path HTTP/X.X" STATUS BYTES "referrer" "user-agent"`
//! Nearly identical to nginx combined — shares the same regex pattern with minor differences.

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::NaiveDateTime;
use regex::Regex;

use crate::record::{Format, Level, LogRecord, Value};

use super::LogParser;

// Apache combined format is structurally identical to nginx combined.
// The regex is the same — the difference is that Apache may include
// the ident field (second `-`) as a real value, and bytes can be `-`.
static APACHE_COMBINED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?x)
        (?P<remote_addr>\S+)\s+                          # Client IP
        (?P<ident>\S+)\s+                                # Ident (usually -)
        (?P<remote_user>\S+)\s+                          # Remote user
        \[(?P<timestamp>[^\]]+)\]\s+                     # Timestamp
        "(?P<method>[A-Z]+)\s+                           # HTTP method
        (?P<path>\S+)\s+                                 # Request path
        (?P<protocol>[^"]+)"\s+                          # Protocol
        (?P<status>\d{3})\s+                             # Status code
        (?P<bytes>\d+|-)\s*                              # Bytes sent
        (?:"(?P<referrer>[^"]*)"\s*)?                    # Optional referrer
        (?:"(?P<user_agent>[^"]*)")?                     # Optional user-agent
    "#,
    )
    .expect("valid regex")
});

/// Parser for Apache combined access log format.
pub struct ApacheCombinedParser;

impl LogParser for ApacheCombinedParser {
    fn format(&self) -> Format {
        Format::ApacheCombined
    }

    fn parse_line<'a>(&self, line: &'a str, line_number: u64) -> Option<LogRecord<'a>> {
        let caps = APACHE_COMBINED_RE.captures(line)?;

        let timestamp = caps.name("timestamp").and_then(|m| {
            NaiveDateTime::parse_from_str(m.as_str(), "%d/%b/%Y:%H:%M:%S %z")
                .ok()
                .map(|dt| dt.and_utc())
                .or_else(|| {
                    NaiveDateTime::parse_from_str(
                        m.as_str().split_whitespace().next()?,
                        "%d/%b/%Y:%H:%M:%S",
                    )
                    .ok()
                    .map(|dt| dt.and_utc())
                })
        });

        let status: Option<u16> = caps.name("status").and_then(|m| m.as_str().parse().ok());
        let level = status.map(|s| match s {
            200..=299 => Level::Info,
            300..=399 => Level::Info,
            400..=499 => Level::Warn,
            500..=599 => Level::Error,
            _ => Level::Debug,
        });

        let message = caps.name("path").map(|m| m.as_str());

        let mut fields = HashMap::new();

        if let Some(m) = caps.name("remote_addr") {
            fields.insert("remote_addr", Value::Str(m.as_str()));
        }
        if let Some(m) = caps.name("method") {
            fields.insert("method", Value::Str(m.as_str()));
        }
        if let Some(m) = caps.name("path") {
            fields.insert("path", Value::Str(m.as_str()));
        }
        if let Some(m) = caps.name("protocol") {
            fields.insert("protocol", Value::Str(m.as_str()));
        }
        if let Some(s) = status {
            fields.insert("status", Value::Int(i64::from(s)));
        }
        if let Some(m) = caps.name("bytes") {
            let bytes_str = m.as_str();
            if bytes_str != "-"
                && let Ok(b) = bytes_str.parse::<i64>()
            {
                fields.insert("bytes", Value::Int(b));
            }
        }
        if let Some(m) = caps.name("referrer") {
            let r = m.as_str();
            if r != "-" && !r.is_empty() {
                fields.insert("referrer", Value::Str(r));
            }
        }
        if let Some(m) = caps.name("user_agent") {
            let ua = m.as_str();
            if !ua.is_empty() && ua != "-" {
                fields.insert("user_agent", Value::Str(ua));
            }
        }
        if let Some(m) = caps.name("remote_user") {
            let u = m.as_str();
            if u != "-" {
                fields.insert("remote_user", Value::Str(u));
            }
        }

        Some(LogRecord {
            raw: line.as_bytes(),
            timestamp,
            level,
            message,
            fields,
            format: Format::ApacheCombined,
            line_number,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_apache_combined() {
        let parser = ApacheCombinedParser;
        let line = r#"192.168.1.1 - frank [20/Mar/2026:10:15:30 +0000] "GET /index.html HTTP/1.1" 200 2326 "http://example.com/" "Mozilla/5.0""#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.format, Format::ApacheCombined);
        assert!(record.timestamp.is_some());
        assert_eq!(record.level, Some(Level::Info));
        assert_eq!(
            record.fields.get("remote_addr"),
            Some(&Value::Str("192.168.1.1"))
        );
        assert_eq!(record.fields.get("method"), Some(&Value::Str("GET")));
        assert_eq!(record.fields.get("status"), Some(&Value::Int(200)));
        assert_eq!(record.fields.get("bytes"), Some(&Value::Int(2326)));
        assert_eq!(record.fields.get("remote_user"), Some(&Value::Str("frank")));
    }

    #[test]
    fn parse_apache_with_dash_bytes() {
        let parser = ApacheCombinedParser;
        let line =
            r#"10.0.0.1 - - [20/Mar/2026:10:15:30 +0000] "HEAD /health HTTP/1.1" 204 - "-" "-""#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert!(!record.fields.contains_key("bytes"));
        assert_eq!(record.fields.get("status"), Some(&Value::Int(204)));
    }

    #[test]
    fn parse_apache_without_referrer_and_ua() {
        let parser = ApacheCombinedParser;
        let line = r#"10.0.0.1 - - [20/Mar/2026:10:15:30 +0000] "GET /api HTTP/1.1" 200 100"#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.fields.get("status"), Some(&Value::Int(200)));
    }

    #[test]
    fn reject_non_apache() {
        let parser = ApacheCombinedParser;
        assert!(parser.parse_line(r#"{"json":"line"}"#, 1).is_none());
        assert!(parser.parse_line("level=info msg=hello", 1).is_none());
    }
}
