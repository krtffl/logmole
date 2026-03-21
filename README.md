# logmole

Fast, format-agnostic CLI log analyzer with built-in anomaly detection.

```
logmole --where 'status >= 500 AND latency_ms > 2s' --last 1h access.log
```

## Features

- **Format auto-detection**: JSON, logfmt, syslog (RFC 3164/5424), nginx combined/error, Apache combined, custom regex patterns
- **Query DSL**: Field comparisons (`status >= 500`), time ranges (`--last 1h`), string matching (`contains`, `matches`), boolean logic (`AND`, `OR`, `NOT`)
- **Pattern analysis**: Log template extraction (Drain algorithm), error frequency counts, latency percentiles (p50/p90/p95/p99)
- **Anomaly detection**: Error rate spikes (z-score), novel patterns, frequency deviations — no other CLI tool does this
- **Fast**: Memory-mapped I/O for large files, zero-copy parsing, single-pass pipeline
- **Output formats**: Colored terminal, JSON (pipe-friendly), CSV

## Installation

```bash
cargo install logmole
```

Or build from source:

```bash
git clone https://github.com/krtffl/logmole.git
cd logmole
cargo build --release
```

## Quick Start

```bash
# Auto-detect format, show all lines
logmole /var/log/nginx/access.log

# Filter by status and time range
logmole --where 'status >= 500' --last 1h access.log

# Pattern summary with percentiles
logmole --summary access.log

# Pipe-friendly JSON output
logmole --where 'level == "error"' app.log | jq .

# Multiple files via glob
logmole /var/log/nginx/*.log

# Read from stdin
cat access.log | logmole -

# Force format (skip auto-detection)
logmole -f syslog /var/log/syslog
```

## Query DSL

```bash
# Field comparisons
logmole --where 'status >= 500' access.log
logmole --where 'latency_ms > 2s' access.log        # duration: 2s = 2000ms

# String matching
logmole --where 'message contains "timeout"' app.log
logmole --where 'message matches "E\d{4}"' app.log   # regex

# Boolean logic
logmole --where 'status >= 500 AND level == "error"' access.log
logmole --where 'status == 404 OR status == 503' access.log
logmole --where 'NOT level == "debug"' app.log

# Parentheses for precedence
logmole --where '(status >= 500 OR status == 0) AND message contains "timeout"' access.log

# Time filters
logmole --last 1h access.log                          # last hour
logmole --since "2026-03-20 14:00" access.log         # since timestamp
logmole --since "2026-03-20" --until "2026-03-21" access.log

# Null checks
logmole --where 'user_id != null' app.log             # only lines with user_id
```

**Operators**: `>=`, `<=`, `>`, `<`, `==`, `!=`, `contains`, `matches`

**Duration format**: `500ms`, `2s`, `30m`, `1h`, `2d`, `1h30m`

## Anomaly Detection

logmole automatically detects anomalies in your logs:

- **Error rate spikes**: Z-score against rolling baseline (threshold: 3.0)
- **Novel patterns**: Log templates not seen during the first 80% of the file
- **Frequency deviations**: Templates appearing 3x more or less than baseline

```bash
# Show anomalies above default threshold (0.5)
logmole access.log

# Lower threshold to see more anomalies
logmole --anomaly-threshold 0.3 access.log

# Disable anomaly detection (faster)
logmole --no-anomaly access.log
```

Anomalous lines are marked with `[ANOMALY 0.85]` and reasons in human output, or `_anomaly_score`/`_anomaly_reasons` fields in JSON output.

## Summary Mode

```bash
logmole --summary access.log
```

Outputs:
- **Top patterns**: Most frequent log templates with counts
- **Level distribution**: Fatal/Error/Warn/Info/Debug counts
- **Latency percentiles**: p50, p90, p95, p99, max (auto-detects latency fields)
- **Anomaly count**: Number of detected anomalies

## Supported Formats

| Format | Auto-detected | Example |
|--------|:---:|---------|
| JSON | Yes | `{"level":"info","message":"ok"}` |
| logfmt | Yes | `level=info msg="ok" status=200` |
| Syslog RFC 5424 | Yes | `<165>1 2026-03-20T10:00:00Z host app ...` |
| Syslog RFC 3164 | Yes | `Mar 20 10:00:00 host sshd[123]: ...` |
| Nginx combined | Yes | `10.0.0.1 - - [20/Mar/...] "GET /path" 200 ...` |
| Nginx error | Yes | `2026/03/20 10:00:00 [error] 123#0: ...` |
| Apache combined | Yes | Same as nginx combined |
| Custom regex | Via config | User-defined patterns in TOML |

## Custom Formats

Create `~/.config/logmole/logmole.toml`:

```toml
[[custom_formats]]
name = "myapp"
pattern = '(?P<timestamp>\S+)\s+\[(?P<level>\w+)\]\s+(?P<message>.*)'
timestamp_format = "%Y-%m-%dT%H:%M:%S%.fZ"
```

## Output Formats

| Mode | When | Flag |
|------|------|------|
| Human (colored) | TTY detected | `-F human` |
| JSON (one object/line) | Piped output | `-F json` |
| CSV | Explicitly requested | `-F csv` |

## Exit Codes

| Code | Meaning |
|------|---------|
| 0 | Success |
| 1 | No matches (with `--where`) |
| 2 | Usage error (bad args, invalid query) |
| 3 | I/O error (file not found) |
| 4 | Format detection failed |

## Library

`logmole-core` is a reusable library crate:

```rust
use logmole_core::{detect_format, parse_line, Format};

let lines = &[r#"{"level":"info","message":"hello"}"#];
let format = detect_format(lines);
let record = parse_line(lines[0], format).unwrap();

assert_eq!(record.message, Some("hello"));
```

## License

MIT OR Apache-2.0
