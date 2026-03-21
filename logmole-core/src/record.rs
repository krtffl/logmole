//! Common representation for a parsed log line, regardless of source format.

use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

/// Common representation for a parsed log line.
/// All parsers produce this type.
#[derive(Debug)]
pub struct LogRecord<'a> {
    /// Raw line bytes (zero-copy reference to input)
    pub raw: &'a [u8],
    /// Parsed timestamp (None if not detected)
    pub timestamp: Option<DateTime<Utc>>,
    /// Log level (None if not detected)
    pub level: Option<Level>,
    /// Message body
    pub message: Option<&'a str>,
    /// Structured fields (key-value pairs extracted from the line)
    pub fields: HashMap<&'a str, Value<'a>>,
    /// Detected source format
    pub format: Format,
    /// Line number in the source
    pub line_number: u64,
}

/// Log severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

impl Level {
    /// Returns the level name as a lowercase string.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
            Self::Fatal => "fatal",
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A parsed field value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a> {
    Str(&'a str),
    Int(i64),
    Float(f64),
    Bool(bool),
    Null,
}

impl fmt::Display for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Str(s) => f.write_str(s),
            Self::Int(i) => write!(f, "{i}"),
            Self::Float(v) => write!(f, "{v}"),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Null => f.write_str("null"),
        }
    }
}

/// Detected or specified log format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Logfmt,
    Syslog3164,
    Syslog5424,
    NginxCombined,
    NginxError,
    ApacheCombined,
    PlainText,
}

impl Format {
    /// Returns the format name as a lowercase string.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Logfmt => "logfmt",
            Self::Syslog3164 => "syslog3164",
            Self::Syslog5424 => "syslog5424",
            Self::NginxCombined => "nginx",
            Self::NginxError => "nginx-error",
            Self::ApacheCombined => "apache",
            Self::PlainText => "plain",
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Format {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "json" => Ok(Self::Json),
            "logfmt" => Ok(Self::Logfmt),
            "syslog3164" | "syslog" => Ok(Self::Syslog3164),
            "syslog5424" => Ok(Self::Syslog5424),
            "nginx" | "nginx-combined" => Ok(Self::NginxCombined),
            "nginx-error" => Ok(Self::NginxError),
            "apache" | "apache-combined" => Ok(Self::ApacheCombined),
            "plain" | "plaintext" | "text" => Ok(Self::PlainText),
            _ => Err(format!("unknown log format: {s}")),
        }
    }
}
