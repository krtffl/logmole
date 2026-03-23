//! Property-based tests: random inputs should never panic.

use proptest::prelude::*;

use logmole_core::{detect_format, parse_line, Format};

proptest! {
    #[test]
    fn json_parser_no_panic(input in ".*") {
        // Should never panic — result can be Ok or Err
        let _ = parse_line(&input, Format::Json);
    }

    #[test]
    fn logfmt_parser_no_panic(input in ".*") {
        let _ = parse_line(&input, Format::Logfmt);
    }

    #[test]
    fn syslog_parser_no_panic(input in ".*") {
        let _ = parse_line(&input, Format::Syslog3164);
    }

    #[test]
    fn nginx_parser_no_panic(input in ".*") {
        let _ = parse_line(&input, Format::NginxCombined);
    }

    #[test]
    fn detect_format_no_panic(input in ".*") {
        let lines = vec![input.as_str()];
        let _ = detect_format(&lines);
    }

    #[test]
    fn query_lexer_no_panic(input in ".*") {
        let _ = logmole_core::query::compile_query(&input);
    }
}
