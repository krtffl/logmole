//! Nginx log format parsers (combined access log and error log).
//!
//! Combined: `IP - - [DD/Mon/YYYY:HH:MM:SS +ZONE] "METHOD /path HTTP/X.X" STATUS BYTES "referrer" "user-agent"`
//! Error: `YYYY/MM/DD HH:MM:SS [level] PID#TID: *CID message`

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::NaiveDateTime;
use regex::Regex;

use crate::record::{Format, Level, LogRecord, Value};

use super::LogParser;

static NGINX_COMBINED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?x)
        (?P<remote_addr>\S+)\s+                          # Client IP
        (?P<remote_user>\S+)\s+                          # Remote user (usually -)
        (?P<auth_user>\S+)\s+                            # Auth user (usually -)
        \[(?P<timestamp>[^\]]+)\]\s+                     # Timestamp [DD/Mon/YYYY:HH:MM:SS +ZONE]
        "(?P<method>[A-Z]+)\s+                           # HTTP method
        (?P<path>\S+)\s+                                 # Request path
        (?P<protocol>[^"]+)"\s+                          # Protocol
        (?P<status>\d{3})\s+                             # Status code
        (?P<bytes>\d+|-)\s*                              # Body bytes sent
        "(?P<referrer>[^"]*)"\s*                         # Referrer
        "(?P<user_agent>[^"]*)"                          # User-Agent
    "#,
    )
    .expect("valid regex")
});

static NGINX_ERROR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        (?P<timestamp>\d{4}/\d{2}/\d{2}\s+\d{2}:\d{2}:\d{2})  # Timestamp
        \s+\[(?P<level>\w+)\]\s+                                # Level
        (?P<pid>\d+)\#(?P<tid>\d+):\s+                          # PID#TID
        (?:\*(?P<cid>\d+)\s+)?                                  # Optional connection ID
        (?P<message>.*)                                          # Message
    ",
    )
    .expect("valid regex")
});

/// Parser for nginx combined access log format.
pub struct NginxCombinedParser;

impl LogParser for NginxCombinedParser {
    fn format(&self) -> Format {
        Format::NginxCombined
    }

    fn parse_line<'a>(&self, line: &'a str, line_number: u64) -> Option<LogRecord<'a>> {
        let caps = NGINX_COMBINED_RE.captures(line)?;

        let timestamp = caps.name("timestamp").and_then(|m| {
            NaiveDateTime::parse_from_str(m.as_str(), "%d/%b/%Y:%H:%M:%S %z")
                .ok()
                .map(|dt| dt.and_utc())
                .or_else(|| {
                    // Try without timezone
                    NaiveDateTime::parse_from_str(
                        m.as_str().split_whitespace().next()?,
                        "%d/%b/%Y:%H:%M:%S",
                    )
                    .ok()
                    .map(|dt| dt.and_utc())
                })
        });

        // Derive level from HTTP status code
        let status: Option<u16> = caps.name("status").and_then(|m| m.as_str().parse().ok());
        let level = status.map(status_to_level);

        // Build message from method + path + status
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

        Some(LogRecord {
            raw: line.as_bytes(),
            timestamp,
            level,
            message,
            fields,
            format: Format::NginxCombined,
            line_number,
        })
    }
}

/// Parser for nginx error log format.
pub struct NginxErrorParser;

impl LogParser for NginxErrorParser {
    fn format(&self) -> Format {
        Format::NginxError
    }

    fn parse_line<'a>(&self, line: &'a str, line_number: u64) -> Option<LogRecord<'a>> {
        let caps = NGINX_ERROR_RE.captures(line)?;

        let timestamp = caps.name("timestamp").and_then(|m| {
            NaiveDateTime::parse_from_str(m.as_str(), "%Y/%m/%d %H:%M:%S")
                .ok()
                .map(|dt| dt.and_utc())
        });

        let level = caps
            .name("level")
            .and_then(|m| super::json::parse_level(m.as_str()));

        let message = caps
            .name("message")
            .map(|m| m.as_str())
            .filter(|s| !s.is_empty());

        let mut fields = HashMap::new();

        if let Some(m) = caps.name("pid")
            && let Ok(pid) = m.as_str().parse::<i64>()
        {
            fields.insert("pid", Value::Int(pid));
        }
        if let Some(m) = caps.name("tid")
            && let Ok(tid) = m.as_str().parse::<i64>()
        {
            fields.insert("tid", Value::Int(tid));
        }
        if let Some(m) = caps.name("cid")
            && let Ok(cid) = m.as_str().parse::<i64>()
        {
            fields.insert("connection_id", Value::Int(cid));
        }

        Some(LogRecord {
            raw: line.as_bytes(),
            timestamp,
            level,
            message,
            fields,
            format: Format::NginxError,
            line_number,
        })
    }
}

/// Map HTTP status code to log level.
fn status_to_level(status: u16) -> Level {
    match status {
        200..=299 => Level::Info,
        300..=399 => Level::Info,
        400..=499 => Level::Warn,
        500..=599 => Level::Error,
        _ => Level::Debug,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_nginx_combined() {
        let parser = NginxCombinedParser;
        let line = r#"10.0.0.1 - - [20/Mar/2026:10:15:30 +0000] "GET /api/v1/users HTTP/1.1" 200 1234 "https://example.com" "Mozilla/5.0""#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.format, Format::NginxCombined);
        assert!(record.timestamp.is_some());
        assert_eq!(record.level, Some(Level::Info));
        assert_eq!(
            record.fields.get("remote_addr"),
            Some(&Value::Str("10.0.0.1"))
        );
        assert_eq!(record.fields.get("method"), Some(&Value::Str("GET")));
        assert_eq!(
            record.fields.get("path"),
            Some(&Value::Str("/api/v1/users"))
        );
        assert_eq!(record.fields.get("status"), Some(&Value::Int(200)));
        assert_eq!(record.fields.get("bytes"), Some(&Value::Int(1234)));
    }

    #[test]
    fn parse_nginx_combined_error_status() {
        let parser = NginxCombinedParser;
        let line = r#"10.0.0.1 - - [20/Mar/2026:10:15:30 +0000] "POST /api/auth HTTP/1.1" 500 0 "-" "curl/7.68""#;

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.level, Some(Level::Error));
        assert_eq!(record.fields.get("status"), Some(&Value::Int(500)));
    }

    #[test]
    fn parse_nginx_error_log() {
        let parser = NginxErrorParser;
        let line = "2026/03/20 10:15:30 [error] 1234#5678: *9999 upstream timed out (110: Connection timed out)";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.format, Format::NginxError);
        assert!(record.timestamp.is_some());
        assert_eq!(record.level, Some(Level::Error));
        assert_eq!(record.fields.get("pid"), Some(&Value::Int(1234)));
        assert_eq!(record.fields.get("tid"), Some(&Value::Int(5678)));
        assert_eq!(record.fields.get("connection_id"), Some(&Value::Int(9999)));
        assert!(record.message.unwrap().contains("upstream timed out"));
    }

    #[test]
    fn parse_nginx_error_without_connection_id() {
        let parser = NginxErrorParser;
        let line = "2026/03/20 10:15:30 [warn] 1234#0: signal process started";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.level, Some(Level::Warn));
        assert!(!record.fields.contains_key("connection_id"));
    }

    #[test]
    fn reject_non_nginx() {
        let combined = NginxCombinedParser;
        let error = NginxErrorParser;
        assert!(combined.parse_line(r#"{"json":"line"}"#, 1).is_none());
        assert!(error.parse_line("level=info msg=hello", 1).is_none());
    }

    #[test]
    fn status_to_level_mapping() {
        assert_eq!(status_to_level(200), Level::Info);
        assert_eq!(status_to_level(301), Level::Info);
        assert_eq!(status_to_level(404), Level::Warn);
        assert_eq!(status_to_level(500), Level::Error);
        assert_eq!(status_to_level(503), Level::Error);
    }
}
