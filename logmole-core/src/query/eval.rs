//! Expression evaluator: applies a parsed query AST against a LogRecord.

use std::collections::HashMap;
use std::sync::Mutex;

use regex::Regex;

use crate::record::{LogRecord, Value};

use super::ast::{Comparison, Expr, FieldRef, LiteralValue, Operator};

/// Thread-safe cache for compiled regex patterns.
/// Avoids recompiling the same regex on every line evaluation.
static REGEX_CACHE: std::sync::LazyLock<Mutex<HashMap<String, Option<Regex>>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

fn get_cached_regex(pattern: &str) -> Option<Regex> {
    let mut cache = REGEX_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache
        .entry(pattern.to_owned())
        .or_insert_with(|| Regex::new(pattern).ok())
        .clone()
}

/// Evaluate a query expression against a log record.
/// Returns `true` if the record matches the query.
pub fn evaluate(expr: &Expr, record: &LogRecord<'_>) -> bool {
    match expr {
        Expr::And(left, right) => evaluate(left, record) && evaluate(right, record),
        Expr::Or(left, right) => evaluate(left, record) || evaluate(right, record),
        Expr::Not(inner) => !evaluate(inner, record),
        Expr::Comparison(cmp) => evaluate_comparison(cmp, record),
    }
}

fn evaluate_comparison(cmp: &Comparison, record: &LogRecord<'_>) -> bool {
    let field_value = resolve_field(&cmp.field, record);

    // Null handling: field == null → true iff field is missing
    if cmp.value == LiteralValue::Null {
        return match cmp.op {
            Operator::Eq => field_value.is_none(),
            Operator::Neq => field_value.is_some(),
            _ => false, // Other comparisons with null → false
        };
    }

    // Missing field → comparison evaluates to false (line excluded)
    let field_value = match field_value {
        Some(v) => v,
        None => return false,
    };

    match cmp.op {
        Operator::Eq => values_equal(&field_value, &cmp.value),
        Operator::Neq => !values_equal(&field_value, &cmp.value),
        Operator::Gt => compare_ordered(&field_value, &cmp.value).is_some_and(|o| o.is_gt()),
        Operator::Lt => compare_ordered(&field_value, &cmp.value).is_some_and(|o| o.is_lt()),
        Operator::Gte => compare_ordered(&field_value, &cmp.value).is_some_and(|o| o.is_ge()),
        Operator::Lte => compare_ordered(&field_value, &cmp.value).is_some_and(|o| o.is_le()),
        Operator::Contains => evaluate_contains(&field_value, &cmp.value),
        Operator::Matches => evaluate_matches(&field_value, &cmp.value),
    }
}

/// Resolve a field reference to a value from the record.
fn resolve_field<'a>(field: &FieldRef, record: &'a LogRecord<'_>) -> Option<ResolvedValue<'a>> {
    if field.is_simple() {
        let name = field.name();
        // Check well-known fields first
        match name {
            "level" => record
                .level
                .map(|l| ResolvedValue::Str(l.as_str().to_string())),
            "message" | "msg" => record.message.map(|m| ResolvedValue::Str(m.to_string())),
            "timestamp" | "time" | "ts" => record
                .timestamp
                .map(|ts| ResolvedValue::Str(ts.to_rfc3339())),
            "line" | "line_number" => Some(ResolvedValue::Int(record.line_number as i64)),
            "format" => Some(ResolvedValue::Str(record.format.as_str().to_string())),
            _ => record.fields.get(name).map(value_to_resolved),
        }
    } else {
        // Dotted paths: only support simple lookup in fields map
        // For nested access, we'd need nested Value types (future enhancement)
        None
    }
}

/// Internal resolved value for comparison (owned, not borrowed).
#[derive(Debug)]
enum ResolvedValue<'a> {
    Str(String),
    StrRef(&'a str),
    Int(i64),
    Float(f64),
    Bool(bool),
}

fn value_to_resolved<'a>(v: &'a Value<'a>) -> ResolvedValue<'a> {
    match v {
        Value::Str(s) => ResolvedValue::StrRef(s),
        Value::Int(i) => ResolvedValue::Int(*i),
        Value::Float(f) => ResolvedValue::Float(*f),
        Value::Bool(b) => ResolvedValue::Bool(*b),
        Value::Null => ResolvedValue::Str(String::new()),
    }
}

fn resolved_as_str<'a>(v: &'a ResolvedValue<'a>) -> Option<&'a str> {
    match v {
        ResolvedValue::Str(s) => Some(s.as_str()),
        ResolvedValue::StrRef(s) => Some(s),
        _ => None,
    }
}

fn resolved_as_f64(v: &ResolvedValue<'_>) -> Option<f64> {
    match v {
        ResolvedValue::Int(i) => Some(*i as f64),
        ResolvedValue::Float(f) => Some(*f),
        // Type coercion: string → number
        ResolvedValue::Str(s) => s.parse::<f64>().ok(),
        ResolvedValue::StrRef(s) => s.parse::<f64>().ok(),
        _ => None,
    }
}

fn literal_as_f64(v: &LiteralValue) -> Option<f64> {
    match v {
        LiteralValue::Int(i) => Some(*i as f64),
        LiteralValue::Float(f) => Some(*f),
        LiteralValue::Duration(ms) => Some(*ms as f64),
        LiteralValue::String(s) => s.parse::<f64>().ok(),
        _ => None,
    }
}

fn values_equal(field: &ResolvedValue<'_>, literal: &LiteralValue) -> bool {
    match (field, literal) {
        (ResolvedValue::Int(a), LiteralValue::Int(b)) => *a == *b,
        (ResolvedValue::Float(a), LiteralValue::Float(b)) => (*a - *b).abs() < f64::EPSILON,
        (ResolvedValue::Bool(a), LiteralValue::Bool(b)) => *a == *b,
        // String comparisons (case-insensitive for level-like fields)
        (_, LiteralValue::String(b)) => {
            resolved_as_str(field).is_some_and(|a| a.eq_ignore_ascii_case(b))
        }
        // Cross-type coercion: string field "500" == int 500
        (_, LiteralValue::Int(b)) => {
            if let Some(a) = resolved_as_f64(field) {
                (a - *b as f64).abs() < f64::EPSILON
            } else {
                false
            }
        }
        (_, LiteralValue::Float(b)) => {
            resolved_as_f64(field).is_some_and(|a| (a - *b).abs() < f64::EPSILON)
        }
        _ => false,
    }
}

fn compare_ordered(
    field: &ResolvedValue<'_>,
    literal: &LiteralValue,
) -> Option<std::cmp::Ordering> {
    // Try numeric comparison first
    if let (Some(a), Some(b)) = (resolved_as_f64(field), literal_as_f64(literal)) {
        return a.partial_cmp(&b);
    }

    // String comparison
    if let (Some(a), LiteralValue::String(b)) = (resolved_as_str(field), literal) {
        return Some(a.cmp(b.as_str()));
    }

    None
}

fn evaluate_contains(field: &ResolvedValue<'_>, literal: &LiteralValue) -> bool {
    let haystack = match resolved_as_str(field) {
        Some(s) => s,
        None => return false,
    };
    match literal {
        LiteralValue::String(needle) => haystack.to_lowercase().contains(&needle.to_lowercase()),
        _ => false,
    }
}

fn evaluate_matches(field: &ResolvedValue<'_>, literal: &LiteralValue) -> bool {
    let haystack = match resolved_as_str(field) {
        Some(s) => s,
        None => return false,
    };
    match literal {
        LiteralValue::String(pattern) => get_cached_regex(pattern)
            .map(|re| re.is_match(haystack))
            .unwrap_or(false),
        _ => false,
    }
}

#[cfg(test)]
mod tests {

    use chrono::Utc;

    use crate::query::lexer::tokenize;
    use crate::query::parser;
    use crate::record::{Format, Level, LogRecord, Value};

    use super::*;

    fn make_record<'a>(
        level: Option<Level>,
        message: Option<&'a str>,
        fields: Vec<(&'a str, Value<'a>)>,
    ) -> LogRecord<'a> {
        LogRecord {
            raw: b"",
            timestamp: Some(Utc::now()),
            level,
            message,
            fields: fields.into_iter().collect(),
            format: Format::Json,
            line_number: 1,
        }
    }

    fn eval_query(query: &str, record: &LogRecord<'_>) -> bool {
        let tokens = tokenize(query).unwrap();
        let expr = parser::parse(&tokens).unwrap();
        evaluate(&expr, record)
    }

    #[test]
    fn eval_status_gte() {
        let record = make_record(None, None, vec![("status", Value::Int(503))]);
        assert!(eval_query("status >= 500", &record));
        assert!(!eval_query("status >= 600", &record));
    }

    #[test]
    fn eval_status_eq() {
        let record = make_record(None, None, vec![("status", Value::Int(200))]);
        assert!(eval_query("status == 200", &record));
        assert!(!eval_query("status == 404", &record));
    }

    #[test]
    fn eval_string_equality() {
        let record = make_record(Some(Level::Error), None, vec![]);
        assert!(eval_query("level == \"error\"", &record));
        assert!(eval_query("level == error", &record)); // case-insensitive
        assert!(!eval_query("level == \"info\"", &record));
    }

    #[test]
    fn eval_contains() {
        let record = make_record(None, Some("connection timeout after 30s"), vec![]);
        assert!(eval_query(r#"message contains "timeout""#, &record));
        assert!(eval_query(r#"message contains "TIMEOUT""#, &record)); // case-insensitive
        assert!(!eval_query(r#"message contains "error""#, &record));
    }

    #[test]
    fn eval_matches_regex() {
        let record = make_record(None, Some("error code: E1234"), vec![]);
        assert!(eval_query(r#"message matches "E\d{4}""#, &record));
        assert!(!eval_query(r#"message matches "^ok""#, &record));
    }

    #[test]
    fn eval_and_expression() {
        let record = make_record(Some(Level::Error), None, vec![("status", Value::Int(500))]);
        assert!(eval_query("status >= 500 AND level == \"error\"", &record));
        assert!(!eval_query("status >= 500 AND level == \"info\"", &record));
    }

    #[test]
    fn eval_or_expression() {
        let record = make_record(None, None, vec![("status", Value::Int(404))]);
        assert!(eval_query("status == 404 OR status == 500", &record));
        assert!(!eval_query("status == 200 OR status == 500", &record));
    }

    #[test]
    fn eval_not_expression() {
        let record = make_record(Some(Level::Info), None, vec![]);
        assert!(eval_query("NOT level == \"error\"", &record));
        assert!(!eval_query("NOT level == \"info\"", &record));
    }

    #[test]
    fn eval_missing_field_is_false() {
        let record = make_record(None, None, vec![]);
        assert!(!eval_query("status >= 500", &record));
    }

    #[test]
    fn eval_null_comparison() {
        let record_with = make_record(None, None, vec![("status", Value::Int(200))]);
        let record_without: LogRecord<'_> = make_record(None, None, vec![]);

        assert!(!eval_query("status == null", &record_with));
        assert!(eval_query("status == null", &record_without));
        assert!(eval_query("status != null", &record_with));
    }

    #[test]
    fn eval_string_to_int_coercion() {
        let record = make_record(None, None, vec![("status", Value::Str("503"))]);
        assert!(eval_query("status >= 500", &record));
    }

    #[test]
    fn eval_duration_comparison() {
        let record = make_record(None, None, vec![("latency_ms", Value::Int(5000))]);
        assert!(eval_query("latency_ms > 2s", &record)); // 2s = 2000ms
        assert!(!eval_query("latency_ms > 10s", &record));
    }

    #[test]
    fn eval_complex_expression() {
        let record = make_record(
            Some(Level::Error),
            Some("connection timeout"),
            vec![("status", Value::Int(503))],
        );
        assert!(eval_query(
            r#"(status >= 500 OR status == 0) AND message contains "timeout""#,
            &record
        ));
    }

    #[test]
    fn eval_float_comparison() {
        let record = make_record(None, None, vec![("latency", Value::Float(42.5))]);
        assert!(eval_query("latency > 40.0", &record));
        assert!(!eval_query("latency > 50.0", &record));
    }
}
