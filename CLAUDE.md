# logmole

Fast, format-agnostic CLI log analyzer with built-in anomaly detection.
First project (P1) in a 7-product portfolio. Produces `logmole-core` library consumed by P3 (anomalog) and P5 (anomalog-pro).

## Commands

| Command | Description |
|---------|-------------|
| `cargo build` | Build all workspace crates |
| `cargo test` | Run all tests |
| `cargo clippy --all-targets -- -D warnings` | Lint with pedantic warnings as errors |
| `cargo fmt --check` | Check formatting |
| `cargo bench -p logmole-benches` | Run benchmarks |
| `cargo install --path logmole-cli` | Install as `logmole` binary |

## Architecture

```
logmole/
├── logmole-core/     # Library crate (reused by P3, P5 via PyO3)
│   └── src/
│       ├── lib.rs        # Public API: detect_format, parse_line, parse_lines
│       ├── record.rs     # LogRecord, Format, Level, Value types
│       ├── error.rs      # LogmoleError (thiserror)
│       ├── detect.rs     # Format auto-detection
│       ├── parser/       # Per-format parsers (json, logfmt, syslog, nginx, apache, custom)
│       ├── query/        # DSL: lexer, parser (recursive descent), AST, evaluator
│       └── analysis/     # Drain templates, frequency, percentiles, anomaly detection
├── logmole-cli/      # Binary crate (thin orchestration layer)
│   └── src/
│       └── main.rs       # clap args, input handling, output formatting
└── benches/          # Criterion benchmarks
```

## Key Patterns

- **Error handling**: `thiserror` for logmole-core errors, `anyhow` for CLI errors
- **Logging**: `tracing` with structured fields (not `println!` or `log`)
- **Testing**: Unit tests in `#[cfg(test)]` modules, integration tests in `tests/`, proptest for parser robustness
- **No `unwrap()` or `expect()`** in logmole-core — use `?` operator
- **Edition 2024** with `clippy::pedantic` as baseline
- **Zero-copy parsing**: Use `&[u8]` and `&str` slices from mmap/buffer
- **Conventional commits**: `feat:`, `fix:`, `refactor:`, `test:`, `docs:`, `ci:`

## Cross-references

- Product definition: /home/krtffl/Documents/product-portfolio/products/P1-logmole.md
- Tech specification: /home/krtffl/Documents/product-portfolio/products/P1-logmole-tech.md
- Portfolio plan: /home/krtffl/Documents/product-portfolio/04-execution-plan.md
- Cross-product interfaces: /home/krtffl/Documents/product-portfolio/cross-product/interfaces.md
