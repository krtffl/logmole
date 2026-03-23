//! Integration tests: end-to-end pipeline (detect -> parse -> query -> analyze).

use logmole_core::{detect_format, parse_lines, query, Format, Level};

const JSON_SAMPLE: &str = include_str!("fixtures/json_sample.log");
const NGINX_SAMPLE: &str = include_str!("fixtures/nginx_sample.log");
const LOGFMT_SAMPLE: &str = include_str!("fixtures/logfmt_sample.log");
const SYSLOG_SAMPLE: &str = include_str!("fixtures/syslog_sample.log");

#[test]
fn json_pipeline() {
    let lines: Vec<&str> = JSON_SAMPLE.lines().collect();
    let format = detect_format(&lines[..lines.len().min(10)]);
    assert_eq!(format, Format::Json);

    let results = parse_lines(JSON_SAMPLE, Some(Format::Json));
    assert_eq!(results.len(), 10);

    let ok_count = results.iter().filter(|r| r.is_ok()).count();
    assert_eq!(ok_count, 10, "all JSON lines should parse");

    let first = results[0].as_ref().unwrap();
    assert_eq!(first.level, Some(Level::Info));
    assert_eq!(first.message, Some("Server started"));

    // Verify error lines exist
    let errors: Vec<_> = results
        .iter()
        .filter_map(|r| r.as_ref().ok())
        .filter(|r| r.level == Some(Level::Error))
        .collect();
    assert_eq!(errors.len(), 2, "should have 2 error lines");
}

#[test]
fn nginx_pipeline() {
    let lines: Vec<&str> = NGINX_SAMPLE.lines().collect();
    let format = detect_format(&lines[..lines.len().min(10)]);
    assert_eq!(format, Format::NginxCombined);

    let results = parse_lines(NGINX_SAMPLE, Some(Format::NginxCombined));
    assert_eq!(results.len(), 10);

    let ok_count = results.iter().filter(|r| r.is_ok()).count();
    assert!(ok_count >= 8, "most nginx lines should parse, got {ok_count}");

    // Verify status code extraction
    let records: Vec<_> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
    let has_status = records
        .iter()
        .any(|r| r.fields.contains_key("status"));
    assert!(has_status, "nginx records should have status field");
}

#[test]
fn logfmt_pipeline() {
    let lines: Vec<&str> = LOGFMT_SAMPLE.lines().collect();
    let format = detect_format(&lines[..lines.len().min(10)]);
    assert_eq!(format, Format::Logfmt);

    let results = parse_lines(LOGFMT_SAMPLE, Some(Format::Logfmt));
    assert_eq!(results.len(), 10);

    let ok_count = results.iter().filter(|r| r.is_ok()).count();
    assert_eq!(ok_count, 10, "all logfmt lines should parse");

    let first = results[0].as_ref().unwrap();
    assert_eq!(first.level, Some(Level::Info));
    assert_eq!(first.message, Some("Server started"));
}

#[test]
fn syslog_pipeline() {
    let lines: Vec<&str> = SYSLOG_SAMPLE.lines().collect();
    let format = detect_format(&lines[..lines.len().min(10)]);
    assert!(
        format == Format::Syslog3164 || format == Format::Syslog5424,
        "should detect syslog format, got {format:?}"
    );

    let results = parse_lines(SYSLOG_SAMPLE, Some(format));
    assert_eq!(results.len(), 10);

    let ok_count = results.iter().filter(|r| r.is_ok()).count();
    assert!(ok_count >= 8, "most syslog lines should parse, got {ok_count}");
}

#[test]
fn query_filtering() {
    let results = parse_lines(JSON_SAMPLE, Some(Format::Json));
    let filter = query::compile_query("level == \"error\"").expect("query should compile");

    let matching: Vec<_> = results
        .iter()
        .filter_map(|r| r.as_ref().ok())
        .filter(|r| filter(r))
        .collect();

    assert_eq!(matching.len(), 2, "should match 2 error lines");
    for m in &matching {
        assert_eq!(m.level, Some(Level::Error));
    }
}

#[test]
fn query_with_field_comparison() {
    let results = parse_lines(JSON_SAMPLE, Some(Format::Json));
    let filter = query::compile_query("latency_ms > 100").expect("query should compile");

    let matching: Vec<_> = results
        .iter()
        .filter_map(|r| r.as_ref().ok())
        .filter(|r| filter(r))
        .collect();

    assert!(
        !matching.is_empty(),
        "should match lines with latency > 100ms"
    );
}

#[test]
fn empty_input_produces_empty_results() {
    let results = parse_lines("", None);
    assert!(results.is_empty());
}

#[test]
fn wrong_format_graceful_degradation() {
    // Feed nginx lines to JSON parser — most should fail, none should panic
    let results = parse_lines(NGINX_SAMPLE, Some(Format::Json));
    assert_eq!(results.len(), 10);

    let err_count = results.iter().filter(|r| r.is_err()).count();
    assert!(err_count >= 8, "most lines should fail JSON parsing");
}
