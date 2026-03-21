//! Query DSL: lexer, parser, AST, and evaluator.
//!
//! Parse a query string like `status >= 500 AND message contains "timeout"`
//! into an AST, then evaluate it against `LogRecord` values.

pub mod ast;
pub mod eval;
pub mod lexer;
pub mod parser;

use crate::error::LogmoleError;
use crate::record::LogRecord;

/// A compiled query filter that can be evaluated against log records.
pub type QueryFilter = Box<dyn Fn(&LogRecord<'_>) -> bool>;

/// Compile a query string into an evaluable filter.
/// Returns a closure that can be called on each `LogRecord`.
pub fn compile_query(query: &str) -> Result<QueryFilter, LogmoleError> {
    let tokens = lexer::tokenize(query).map_err(|e| LogmoleError::QueryError(e.to_string()))?;
    let expr = parser::parse(&tokens).map_err(|e| LogmoleError::QueryError(e.to_string()))?;

    Ok(Box::new(move |record| eval::evaluate(&expr, record)))
}
