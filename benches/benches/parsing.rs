//! Parser throughput benchmarks.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};

use logmole_core::ParserRegistry;
use logmole_core::record::Format;

const JSON_LINE: &str = r#"{"timestamp":"2026-03-20T10:00:00Z","level":"info","message":"request completed","status":200,"latency_ms":42}"#;

const LOGFMT_LINE: &str =
    r#"time=2026-03-20T10:00:00Z level=info msg="request completed" status=200 latency_ms=42"#;

const NGINX_LINE: &str = r#"10.0.0.1 - - [20/Mar/2026:10:15:30 +0000] "GET /api/v1/users HTTP/1.1" 200 1234 "https://example.com" "Mozilla/5.0""#;

const SYSLOG_LINE: &str =
    "Mar 20 10:15:30 myhost sshd[12345]: Accepted publickey for user from 10.0.0.1";

fn bench_single_line_parsing(c: &mut Criterion) {
    let registry = ParserRegistry::new();
    let mut group = c.benchmark_group("parse_single_line");

    for (name, line, format) in [
        ("json", JSON_LINE, Format::Json),
        ("logfmt", LOGFMT_LINE, Format::Logfmt),
        ("nginx", NGINX_LINE, Format::NginxCombined),
        ("syslog3164", SYSLOG_LINE, Format::Syslog3164),
    ] {
        group.bench_with_input(BenchmarkId::new("parse", name), line, |b, line| {
            b.iter(|| registry.parse_line(black_box(line), format, 1));
        });
    }

    group.finish();
}

fn bench_format_detection(c: &mut Criterion) {
    let mut group = c.benchmark_group("format_detection");

    let json_sample: Vec<&str> = (0..10).map(|_| JSON_LINE).collect();
    let logfmt_sample: Vec<&str> = (0..10).map(|_| LOGFMT_LINE).collect();
    let nginx_sample: Vec<&str> = (0..10).map(|_| NGINX_LINE).collect();

    group.bench_function("detect_json", |b| {
        b.iter(|| logmole_core::detect_format(black_box(&json_sample)));
    });
    group.bench_function("detect_logfmt", |b| {
        b.iter(|| logmole_core::detect_format(black_box(&logfmt_sample)));
    });
    group.bench_function("detect_nginx", |b| {
        b.iter(|| logmole_core::detect_format(black_box(&nginx_sample)));
    });

    group.finish();
}

fn bench_multi_line_throughput(c: &mut Criterion) {
    let mut group = c.benchmark_group("multi_line_throughput");

    for (name, line, count) in [
        ("json_1k", JSON_LINE, 1_000),
        ("json_10k", JSON_LINE, 10_000),
        ("logfmt_1k", LOGFMT_LINE, 1_000),
        ("logfmt_10k", LOGFMT_LINE, 10_000),
        ("nginx_1k", NGINX_LINE, 1_000),
        ("nginx_10k", NGINX_LINE, 10_000),
    ] {
        let input: String = (0..count).map(|_| line).collect::<Vec<_>>().join("\n");

        let bytes = input.len() as u64;
        group.throughput(Throughput::Bytes(bytes));

        group.bench_with_input(BenchmarkId::new("parse_lines", name), &input, |b, input| {
            b.iter(|| logmole_core::parse_lines(black_box(input), None));
        });
    }

    group.finish();
}

fn bench_query_evaluation(c: &mut Criterion) {
    let mut group = c.benchmark_group("query_evaluation");

    let filter = logmole_core::query::compile_query("status >= 500 AND level == \"error\"")
        .expect("valid query");

    let registry = ParserRegistry::new();
    let record = registry
        .parse_line(JSON_LINE, Format::Json, 1)
        .expect("valid json");

    group.bench_function("eval_compound_query", |b| {
        b.iter(|| filter(black_box(&record)));
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_single_line_parsing,
    bench_format_detection,
    bench_multi_line_throughput,
    bench_query_evaluation,
);
criterion_main!(benches);
