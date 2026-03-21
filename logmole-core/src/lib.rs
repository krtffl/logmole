//! logmole-core: Format-agnostic log parsing library with anomaly detection.
//!
//! This library provides the core parsing, querying, and analysis capabilities
//! for the logmole CLI tool. It is also consumed by P3 (anomalog) via PyO3.
//!
//! # Quick start
//!
//! ```
//! use logmole_core::{detect_format, parse_line, Format};
//!
//! let lines = &["r{\"level\":\"info\",\"message\":\"hello\"}"];
//! let format = detect_format(lines);
//! ```

pub mod analysis;
pub mod detect;
pub mod error;
pub mod parser;
pub mod query;
pub mod record;

pub use error::LogmoleError;
pub use parser::ParserRegistry;
pub use record::{Format, Level, LogRecord, Value};

/// Detect the log format from a sample of lines.
///
/// Tries each parser in priority order, returns the format with the highest
/// success rate. Falls back to `PlainText` if no parser matches >= 50%.
pub fn detect_format(lines: &[&str]) -> Format {
    detect::detect_format(lines)
}

/// Parse a single log line in the given format.
///
/// Returns a `LogRecord` on success, or `LogmoleError::ParseError` if the line
/// doesn't match the format.
pub fn parse_line(line: &str, format: Format) -> Result<LogRecord<'_>, LogmoleError> {
    let registry = ParserRegistry::new();
    registry.parse_line(line, format, 0)
}

/// Parse all lines, auto-detecting format if not specified.
///
/// Lines that fail to parse yield `Err` (not fatal). The caller can count
/// parse failures and decide whether to continue.
pub fn parse_lines(
    input: &str,
    format: Option<Format>,
) -> Vec<Result<LogRecord<'_>, LogmoleError>> {
    let registry = ParserRegistry::new();
    let lines: Vec<&str> = input.lines().collect();

    if lines.is_empty() {
        return Vec::new();
    }

    let resolved_format = format.unwrap_or_else(|| {
        let sample: Vec<&str> = lines.iter().take(detect::SAMPLE_SIZE).copied().collect();
        registry.detect(&sample)
    });

    lines
        .into_iter()
        .enumerate()
        .map(|(i, line)| registry.parse_line(line, resolved_format, i as u64 + 1))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_and_parse_json() {
        let input = r#"{"level":"info","message":"hello"}
{"level":"error","message":"world"}"#;

        let results = parse_lines(input, None);

        assert_eq!(results.len(), 2);
        let first = results[0].as_ref().expect("first line should parse");
        assert_eq!(first.format, Format::Json);
        assert_eq!(first.level, Some(Level::Info));
        assert_eq!(first.message, Some("hello"));
    }

    #[test]
    fn detect_and_parse_logfmt() {
        let input = "level=info msg=hello status=200\nlevel=error msg=world status=500\n";

        let results = parse_lines(input, None);

        assert_eq!(results.len(), 2);
        let first = results[0].as_ref().expect("first line should parse");
        assert_eq!(first.format, Format::Logfmt);
        assert_eq!(first.level, Some(Level::Info));
        assert_eq!(first.message, Some("hello"));
    }

    #[test]
    fn parse_with_explicit_format() {
        let line = r#"{"level":"info","message":"test"}"#;

        let record = parse_line(line, Format::Json).expect("should parse");

        assert_eq!(record.format, Format::Json);
        assert_eq!(record.message, Some("test"));
    }

    #[test]
    fn parse_empty_input() {
        let results = parse_lines("", None);
        assert!(results.is_empty());
    }

    #[test]
    fn parse_lines_with_failures() {
        let input = r#"{"level":"info","message":"ok"}
not json
{"level":"error","message":"fail"}"#;

        let results = parse_lines(input, Some(Format::Json));

        assert_eq!(results.len(), 3);
        assert!(results[0].is_ok());
        assert!(results[1].is_err()); // "not json" fails
        assert!(results[2].is_ok());
    }
}
