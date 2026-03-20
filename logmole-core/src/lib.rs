//! logmole-core: Format-agnostic log parsing library with anomaly detection.
//!
//! This library provides the core parsing, querying, and analysis capabilities
//! for the logmole CLI tool. It is also consumed by P3 (anomalog) via PyO3.

pub mod analysis;
pub mod detect;
pub mod error;
pub mod parser;
pub mod query;
pub mod record;

pub use error::LogmoleError;
pub use record::{Format, Level, LogRecord, Value};

/// Detect the log format from a sample of lines.
/// Tries each parser in priority order, returns the format with the highest success rate.
pub fn detect_format(lines: &[&str]) -> Format {
    todo!("Implement format detection")
}

/// Parse a single log line in the given format.
/// Returns a LogRecord on success, or ParseError if the line doesn't match the format.
pub fn parse_line(line: &str, format: Format) -> Result<LogRecord<'_>, LogmoleError> {
    todo!("Implement line parsing")
}

/// Parse all lines, auto-detecting format if not specified.
/// Lines that fail to parse yield Err (not fatal).
pub fn parse_lines(input: &str, format: Option<Format>) -> Vec<Result<LogRecord<'_>, LogmoleError>> {
    todo!("Implement multi-line parsing")
}
