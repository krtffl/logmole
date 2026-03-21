//! Parser trait and registry for log format parsers.

pub mod apache;
pub mod custom;
pub mod json;
pub mod logfmt;
pub mod nginx;
pub mod syslog;

use crate::error::LogmoleError;
use crate::record::{Format, LogRecord};

/// Trait that all log format parsers implement.
pub trait LogParser: Send + Sync {
    /// Parse a single line into a `LogRecord`.
    /// Returns `None` if the line doesn't match this parser's expected format.
    fn parse_line<'a>(&self, line: &'a str, line_number: u64) -> Option<LogRecord<'a>>;

    /// The format this parser handles.
    fn format(&self) -> Format;

    /// Try to parse a sample of lines, returning the fraction that parsed successfully.
    /// Used by format auto-detection.
    fn detect_score(&self, sample_lines: &[&str]) -> f64 {
        if sample_lines.is_empty() {
            return 0.0;
        }
        let successes = sample_lines
            .iter()
            .filter(|line| self.parse_line(line, 0).is_some())
            .count();
        successes as f64 / sample_lines.len() as f64
    }
}

/// Registry of all available parsers, used for format detection and dispatching.
pub struct ParserRegistry {
    parsers: Vec<Box<dyn LogParser>>,
}

impl ParserRegistry {
    /// Create a registry with all built-in parsers.
    /// Create a registry with all built-in parsers.
    /// Order matters for detection priority: more specific formats first.
    pub fn new() -> Self {
        Self {
            parsers: vec![
                Box::new(json::JsonParser),
                Box::new(logfmt::LogfmtParser),
                Box::new(syslog::Syslog5424Parser),
                Box::new(syslog::Syslog3164Parser),
                Box::new(nginx::NginxCombinedParser),
                Box::new(nginx::NginxErrorParser),
                Box::new(apache::ApacheCombinedParser),
            ],
        }
    }

    /// Detect the best-matching format from a sample of lines.
    /// Returns the format with the highest parse success rate (>= 0.5 threshold).
    /// Falls back to `PlainText` if no parser reaches the threshold.
    pub fn detect(&self, sample_lines: &[&str]) -> Format {
        const MIN_SCORE: f64 = 0.5;

        let mut best_format = Format::PlainText;
        let mut best_score = 0.0_f64;

        for parser in &self.parsers {
            let score = parser.detect_score(sample_lines);
            if score > best_score {
                best_score = score;
                best_format = parser.format();
            }
        }

        if best_score >= MIN_SCORE {
            best_format
        } else {
            Format::PlainText
        }
    }

    /// Get the parser for a specific format.
    /// Returns `None` for `PlainText` (no structured parsing).
    pub fn get(&self, format: Format) -> Option<&dyn LogParser> {
        self.parsers
            .iter()
            .find(|p| p.format() == format)
            .map(|p| p.as_ref())
    }

    /// Parse a single line using the specified format's parser.
    pub fn parse_line<'a>(
        &self,
        line: &'a str,
        format: Format,
        line_number: u64,
    ) -> Result<LogRecord<'a>, LogmoleError> {
        match self.get(format) {
            Some(parser) => {
                parser
                    .parse_line(line, line_number)
                    .ok_or_else(|| LogmoleError::ParseError {
                        line: line_number,
                        reason: format!("line does not match {format} format"),
                    })
            }
            None => Err(LogmoleError::ParseError {
                line: line_number,
                reason: format!("no parser available for {format} format"),
            }),
        }
    }
}

impl Default for ParserRegistry {
    fn default() -> Self {
        Self::new()
    }
}
