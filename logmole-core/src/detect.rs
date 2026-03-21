//! Format auto-detection from sample lines.
//!
//! Runs each parser on a sample of lines and picks the one with the highest
//! success rate. Falls back to `PlainText` if no parser exceeds the threshold.

use crate::parser::ParserRegistry;
use crate::record::Format;

/// Number of lines to sample for format detection.
pub const SAMPLE_SIZE: usize = 10;

/// Detect the log format from a sample of lines.
///
/// Takes the first `SAMPLE_SIZE` lines, runs all parsers, and returns the
/// format with the highest parse success rate (minimum 50%).
pub fn detect_format(lines: &[&str]) -> Format {
    let registry = ParserRegistry::new();
    let sample = if lines.len() > SAMPLE_SIZE {
        &lines[..SAMPLE_SIZE]
    } else {
        lines
    };
    registry.detect(sample)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_json_format() {
        let lines = vec![
            r#"{"level":"info","message":"start"}"#,
            r#"{"level":"info","message":"processing"}"#,
            r#"{"level":"error","message":"failed"}"#,
        ];
        assert_eq!(detect_format(&lines), Format::Json);
    }

    #[test]
    fn detect_logfmt_format() {
        let lines = vec![
            "time=2026-03-20T10:00:00Z level=info msg=start",
            "time=2026-03-20T10:00:01Z level=info msg=processing",
            "time=2026-03-20T10:00:02Z level=error msg=failed",
        ];
        assert_eq!(detect_format(&lines), Format::Logfmt);
    }

    #[test]
    fn detect_plain_text_fallback() {
        let lines = vec![
            "just a regular line",
            "another plain text line",
            "nothing structured here",
        ];
        assert_eq!(detect_format(&lines), Format::PlainText);
    }

    #[test]
    fn detect_empty_input() {
        let lines: Vec<&str> = vec![];
        assert_eq!(detect_format(&lines), Format::PlainText);
    }

    #[test]
    fn detect_mixed_mostly_json() {
        let lines = vec![
            r#"{"level":"info","message":"ok"}"#,
            r#"{"level":"error","message":"fail"}"#,
            "some stray line",
            r#"{"level":"info","message":"back"}"#,
        ];
        assert_eq!(detect_format(&lines), Format::Json);
    }
}
