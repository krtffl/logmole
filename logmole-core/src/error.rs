//! Error types for logmole-core.

use thiserror::Error;

/// All errors that can occur in logmole-core.
#[derive(Error, Debug)]
pub enum LogmoleError {
    #[error("failed to detect log format from sample lines")]
    FormatDetectionFailed,

    #[error("parse error at line {line}: {reason}")]
    ParseError { line: u64, reason: String },

    #[error("invalid query: {0}")]
    QueryError(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("config error: {0}")]
    Config(String),

    #[error("encoding error at line {line}: {reason}")]
    Encoding { line: u64, reason: String },

    #[error("memory-map error: {0}")]
    Mmap(String),

    #[error("analysis error: {0}")]
    Analysis(String),

    #[error("invalid regex pattern: {0}")]
    RegexError(#[from] regex::Error),
}
