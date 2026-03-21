//! Parser throughput benchmarks.

use criterion::{Criterion, criterion_group, criterion_main};

fn bench_json_parsing(c: &mut Criterion) {
    let _input = r#"{"timestamp":"2026-03-20T10:00:00Z","level":"info","message":"request completed","status":200,"latency_ms":42}"#;
    c.bench_function("parse_json_line", |b| {
        b.iter(|| {
            // TODO: benchmark logmole_core::parse_line
        });
    });
}

criterion_group!(benches, bench_json_parsing);
criterion_main!(benches);
