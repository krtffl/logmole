//! Syslog log format parsers (RFC 3164 and RFC 5424).
//!
//! RFC 3164 (BSD syslog): `<PRI>Mon DD HH:MM:SS hostname process[pid]: message`
//! RFC 5424 (modern): `<PRI>VERSION TIMESTAMP HOSTNAME APP-NAME PROCID MSGID SD MSG`

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{DateTime, NaiveDateTime, Utc};
use regex::Regex;

use crate::record::{Format, Level, LogRecord, Value};

use super::LogParser;

// RFC 3164: <PRI>Mon DD HH:MM:SS hostname process[pid]: message
// PRI is optional in many real-world implementations
static SYSLOG_3164_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        (?:<(?P<pri>\d{1,3})>)?                          # Optional PRI
        (?P<month>[A-Z][a-z]{2})\s+                      # Month abbreviation
        (?P<day>\d{1,2})\s+                              # Day
        (?P<time>\d{2}:\d{2}:\d{2})                      # Time
        \s+(?P<hostname>\S+)                             # Hostname
        \s+(?P<process>[^\[:\s]+)                        # Process name
        (?:\[(?P<pid>\d+)\])?                            # Optional PID
        :\s*(?P<message>.*)                              # Message
    ",
    )
    .expect("valid regex")
});

// RFC 5424: <PRI>VERSION TIMESTAMP HOSTNAME APP-NAME PROCID MSGID [SD] MSG
static SYSLOG_5424_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        <(?P<pri>\d{1,3})>                               # PRI (required)
        (?P<version>\d+)\s+                              # Version
        (?P<timestamp>\S+)\s+                            # Timestamp (ISO 8601 or -)
        (?P<hostname>\S+)\s+                             # Hostname
        (?P<appname>\S+)\s+                              # App name
        (?P<procid>\S+)\s+                               # Process ID
        (?P<msgid>\S+)\s+                                # Message ID
        (?P<sd>-|\[.*?\](?:\s*\[.*?\])*)\s*              # Structured data
        (?P<message>.*)                                  # Message
    ",
    )
    .expect("valid regex")
});

/// Syslog RFC 5424 parser.
pub struct Syslog5424Parser;

impl LogParser for Syslog5424Parser {
    fn format(&self) -> Format {
        Format::Syslog5424
    }

    fn parse_line<'a>(&self, line: &'a str, line_number: u64) -> Option<LogRecord<'a>> {
        let caps = SYSLOG_5424_RE.captures(line)?;

        let timestamp = caps.name("timestamp").and_then(|m| {
            let ts = m.as_str();
            if ts == "-" {
                None
            } else {
                ts.parse::<DateTime<Utc>>().ok()
            }
        });

        let level = caps
            .name("pri")
            .and_then(|m| m.as_str().parse::<u8>().ok())
            .map(pri_to_level);

        let message = caps
            .name("message")
            .map(|m| m.as_str())
            .filter(|s| !s.is_empty());

        let mut fields = HashMap::new();

        if let Some(m) = caps.name("hostname")
            && m.as_str() != "-"
        {
            fields.insert("hostname", Value::Str(m.as_str()));
        }
        if let Some(m) = caps.name("appname")
            && m.as_str() != "-"
        {
            fields.insert("appname", Value::Str(m.as_str()));
        }
        if let Some(m) = caps.name("procid")
            && m.as_str() != "-"
        {
            fields.insert("procid", Value::Str(m.as_str()));
        }
        if let Some(m) = caps.name("msgid")
            && m.as_str() != "-"
        {
            fields.insert("msgid", Value::Str(m.as_str()));
        }
        if let Some(m) = caps.name("version")
            && let Ok(v) = m.as_str().parse::<i64>()
        {
            fields.insert("version", Value::Int(v));
        }

        Some(LogRecord {
            raw: line.as_bytes(),
            timestamp,
            level,
            message,
            fields,
            format: Format::Syslog5424,
            line_number,
        })
    }
}

/// Syslog RFC 3164 (BSD) parser.
pub struct Syslog3164Parser;

impl LogParser for Syslog3164Parser {
    fn format(&self) -> Format {
        Format::Syslog3164
    }

    fn parse_line<'a>(&self, line: &'a str, line_number: u64) -> Option<LogRecord<'a>> {
        let caps = SYSLOG_3164_RE.captures(line)?;

        let timestamp = parse_3164_timestamp(&caps);

        let level = caps
            .name("pri")
            .and_then(|m| m.as_str().parse::<u8>().ok())
            .map(pri_to_level);

        let message = caps
            .name("message")
            .map(|m| m.as_str())
            .filter(|s| !s.is_empty());

        let mut fields = HashMap::new();

        if let Some(m) = caps.name("hostname") {
            fields.insert("hostname", Value::Str(m.as_str()));
        }
        if let Some(m) = caps.name("process") {
            fields.insert("process", Value::Str(m.as_str()));
        }
        if let Some(m) = caps.name("pid")
            && let Ok(pid) = m.as_str().parse::<i64>()
        {
            fields.insert("pid", Value::Int(pid));
        }

        Some(LogRecord {
            raw: line.as_bytes(),
            timestamp,
            level,
            message,
            fields,
            format: Format::Syslog3164,
            line_number,
        })
    }
}

/// Parse RFC 3164 timestamp: `Mon DD HH:MM:SS`
/// No year in the format — we assume the current year.
fn parse_3164_timestamp(caps: &regex::Captures<'_>) -> Option<DateTime<Utc>> {
    let month_str = caps.name("month")?.as_str();
    let day_str = caps.name("day")?.as_str();
    let time_str = caps.name("time")?.as_str();

    let month = match month_str {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };

    let day: u32 = day_str.trim().parse().ok()?;
    let year = Utc::now().year();

    let datetime_str = format!("{year}-{month:02}-{day:02} {time_str}");
    let naive = NaiveDateTime::parse_from_str(&datetime_str, "%Y-%m-%d %H:%M:%S").ok()?;
    Some(naive.and_utc())
}

use chrono::Datelike;

/// Convert syslog PRI value to log level.
/// PRI = facility * 8 + severity. Severity 0-7 maps to our levels.
fn pri_to_level(pri: u8) -> Level {
    let severity = pri % 8;
    match severity {
        0 | 1 => Level::Fatal, // Emergency, Alert
        2 => Level::Fatal,     // Critical
        3 => Level::Error,     // Error
        4 => Level::Warn,      // Warning
        5 => Level::Info,      // Notice
        6 => Level::Info,      // Informational
        7 => Level::Debug,     // Debug
        _ => Level::Info,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_syslog_3164_basic() {
        let parser = Syslog3164Parser;
        let line = "Mar 20 10:15:30 myhost sshd[12345]: Accepted publickey for user from 10.0.0.1";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.format, Format::Syslog3164);
        assert!(record.timestamp.is_some());
        assert_eq!(record.fields.get("hostname"), Some(&Value::Str("myhost")));
        assert_eq!(record.fields.get("process"), Some(&Value::Str("sshd")));
        assert_eq!(record.fields.get("pid"), Some(&Value::Int(12345)));
        assert!(record.message.unwrap().contains("Accepted publickey"));
    }

    #[test]
    fn parse_syslog_3164_with_pri() {
        let parser = Syslog3164Parser;
        let line = "<34>Mar 20 10:15:30 myhost sshd[12345]: Connection closed";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.level, Some(Level::Fatal)); // pri 34 = facility 4, severity 2 = critical
    }

    #[test]
    fn parse_syslog_3164_no_pid() {
        let parser = Syslog3164Parser;
        let line = "Mar 20 10:15:30 myhost kernel: Out of memory";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.fields.get("process"), Some(&Value::Str("kernel")));
        assert!(!record.fields.contains_key("pid"));
    }

    #[test]
    fn parse_syslog_5424_basic() {
        let parser = Syslog5424Parser;
        let line = "<165>1 2026-03-20T10:15:30.123Z myhost myapp 1234 ID47 - Application started";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert_eq!(record.format, Format::Syslog5424);
        assert!(record.timestamp.is_some());
        assert_eq!(record.fields.get("hostname"), Some(&Value::Str("myhost")));
        assert_eq!(record.fields.get("appname"), Some(&Value::Str("myapp")));
        assert_eq!(record.fields.get("procid"), Some(&Value::Str("1234")));
        assert_eq!(record.message, Some("Application started"));
    }

    #[test]
    fn parse_syslog_5424_nil_values() {
        let parser = Syslog5424Parser;
        let line = "<13>1 2026-03-20T10:15:30Z - myapp - - - Some message";

        let record = parser.parse_line(line, 1).expect("should parse");

        assert!(!record.fields.contains_key("hostname"));
        assert!(!record.fields.contains_key("procid"));
        assert!(!record.fields.contains_key("msgid"));
    }

    #[test]
    fn reject_non_syslog() {
        let parser_3164 = Syslog3164Parser;
        let parser_5424 = Syslog5424Parser;
        assert!(parser_3164.parse_line(r#"{"json":"line"}"#, 1).is_none());
        assert!(parser_5424.parse_line("level=info msg=hello", 1).is_none());
        assert!(parser_3164.parse_line("", 1).is_none());
    }

    #[test]
    fn pri_to_level_mapping() {
        assert_eq!(pri_to_level(0), Level::Fatal); // emergency
        assert_eq!(pri_to_level(3), Level::Error); // error
        assert_eq!(pri_to_level(4), Level::Warn); // warning
        assert_eq!(pri_to_level(6), Level::Info); // informational
        assert_eq!(pri_to_level(7), Level::Debug); // debug
        // With facility: pri 34 = facility 4 * 8 + severity 2 (critical)
        assert_eq!(pri_to_level(34), Level::Fatal);
    }
}
