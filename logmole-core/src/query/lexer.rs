//! Tokenizer for the query DSL.

/// A token produced by the lexer.
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    /// An identifier (field name).
    Ident(String),
    /// A string literal (double-quoted).
    StringLit(String),
    /// An integer literal.
    IntLit(i64),
    /// A floating-point literal.
    FloatLit(f64),
    /// A duration literal (e.g., `2s`, `500ms`, `1h30m`). Value in milliseconds.
    DurationLit(i64),
    /// `true` or `false`.
    BoolLit(bool),
    /// `null`.
    Null,
    /// `AND` keyword.
    And,
    /// `OR` keyword.
    Or,
    /// `NOT` keyword.
    Not,
    /// `>=`
    Gte,
    /// `<=`
    Lte,
    /// `>`
    Gt,
    /// `<`
    Lt,
    /// `==`
    Eq,
    /// `!=`
    Neq,
    /// `contains` keyword.
    Contains,
    /// `matches` keyword.
    Matches,
    /// `.` (dot for field paths).
    Dot,
    /// `(`
    LParen,
    /// `)`
    RParen,
}

/// A token with its position in the source string.
#[derive(Debug, Clone)]
pub struct SpannedToken {
    pub token: Token,
    pub offset: usize,
}

/// Tokenize a query string into a sequence of tokens.
pub fn tokenize(input: &str) -> Result<Vec<SpannedToken>, LexError> {
    let mut tokens = Vec::new();
    let mut chars = input.char_indices().peekable();

    while let Some(&(pos, ch)) = chars.peek() {
        match ch {
            // Skip whitespace
            ' ' | '\t' | '\n' | '\r' => {
                chars.next();
            }
            // Parentheses
            '(' => {
                tokens.push(SpannedToken {
                    token: Token::LParen,
                    offset: pos,
                });
                chars.next();
            }
            ')' => {
                tokens.push(SpannedToken {
                    token: Token::RParen,
                    offset: pos,
                });
                chars.next();
            }
            // Dot
            '.' => {
                tokens.push(SpannedToken {
                    token: Token::Dot,
                    offset: pos,
                });
                chars.next();
            }
            // Operators starting with >
            '>' => {
                chars.next();
                if chars.peek().is_some_and(|&(_, c)| c == '=') {
                    chars.next();
                    tokens.push(SpannedToken {
                        token: Token::Gte,
                        offset: pos,
                    });
                } else {
                    tokens.push(SpannedToken {
                        token: Token::Gt,
                        offset: pos,
                    });
                }
            }
            // Operators starting with <
            '<' => {
                chars.next();
                if chars.peek().is_some_and(|&(_, c)| c == '=') {
                    chars.next();
                    tokens.push(SpannedToken {
                        token: Token::Lte,
                        offset: pos,
                    });
                } else {
                    tokens.push(SpannedToken {
                        token: Token::Lt,
                        offset: pos,
                    });
                }
            }
            // == or =
            '=' => {
                chars.next();
                if chars.peek().is_some_and(|&(_, c)| c == '=') {
                    chars.next();
                    tokens.push(SpannedToken {
                        token: Token::Eq,
                        offset: pos,
                    });
                } else {
                    // Single = treated as ==
                    tokens.push(SpannedToken {
                        token: Token::Eq,
                        offset: pos,
                    });
                }
            }
            // !=
            '!' => {
                chars.next();
                if chars.peek().is_some_and(|&(_, c)| c == '=') {
                    chars.next();
                    tokens.push(SpannedToken {
                        token: Token::Neq,
                        offset: pos,
                    });
                } else {
                    return Err(LexError {
                        offset: pos,
                        message: "expected '=' after '!'".to_string(),
                    });
                }
            }
            // String literal
            '"' => {
                let s = lex_string(&mut chars, pos)?;
                tokens.push(SpannedToken {
                    token: Token::StringLit(s),
                    offset: pos,
                });
            }
            // Number or duration
            c if c.is_ascii_digit() || c == '-' => {
                let tok = lex_number_or_duration(&mut chars, pos)?;
                tokens.push(SpannedToken {
                    token: tok,
                    offset: pos,
                });
            }
            // Identifier or keyword
            c if c.is_ascii_alphanumeric() || c == '_' => {
                let ident = lex_ident(&mut chars);
                let token = match ident.as_str() {
                    "AND" | "and" => Token::And,
                    "OR" | "or" => Token::Or,
                    "NOT" | "not" => Token::Not,
                    "contains" => Token::Contains,
                    "matches" => Token::Matches,
                    "true" => Token::BoolLit(true),
                    "false" => Token::BoolLit(false),
                    "null" | "nil" => Token::Null,
                    _ => Token::Ident(ident),
                };
                tokens.push(SpannedToken { token, offset: pos });
            }
            _ => {
                return Err(LexError {
                    offset: pos,
                    message: format!("unexpected character: '{ch}'"),
                });
            }
        }
    }

    Ok(tokens)
}

fn lex_string(
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
    start: usize,
) -> Result<String, LexError> {
    chars.next(); // consume opening quote
    let mut s = String::new();
    loop {
        match chars.next() {
            Some((_, '"')) => return Ok(s),
            Some((_, '\\')) => match chars.next() {
                Some((_, '"')) => s.push('"'),
                Some((_, '\\')) => s.push('\\'),
                Some((_, 'n')) => s.push('\n'),
                Some((_, 't')) => s.push('\t'),
                Some((_, 'r')) => s.push('\r'),
                // Preserve unknown escapes literally (important for regex patterns)
                Some((_, c)) => {
                    s.push('\\');
                    s.push(c);
                }
                None => {
                    return Err(LexError {
                        offset: start,
                        message: "unterminated string literal".to_string(),
                    });
                }
            },
            Some((_, c)) => s.push(c),
            None => {
                return Err(LexError {
                    offset: start,
                    message: "unterminated string literal".to_string(),
                });
            }
        }
    }
}

fn lex_number_or_duration(
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
    _start: usize,
) -> Result<Token, LexError> {
    let mut num_str = String::new();
    let mut has_dot = false;

    // Consume sign
    if chars.peek().is_some_and(|&(_, c)| c == '-') {
        num_str.push('-');
        chars.next();
    }

    // Consume digits and decimal point
    while let Some(&(_, c)) = chars.peek() {
        if c.is_ascii_digit() {
            num_str.push(c);
            chars.next();
        } else if c == '.' && !has_dot {
            has_dot = true;
            num_str.push(c);
            chars.next();
        } else {
            break;
        }
    }

    // Check for duration suffix
    if let Some(&(_, c)) = chars.peek()
        && matches!(c, 'h' | 'm' | 's' | 'd')
    {
        return lex_duration(chars, &num_str);
    }

    // Parse as number
    if has_dot {
        let f: f64 = num_str.parse().map_err(|_| LexError {
            offset: _start,
            message: format!("invalid float: {num_str}"),
        })?;
        Ok(Token::FloatLit(f))
    } else {
        let i: i64 = num_str.parse().map_err(|_| LexError {
            offset: _start,
            message: format!("invalid integer: {num_str}"),
        })?;
        Ok(Token::IntLit(i))
    }
}

/// Parse a duration like `2s`, `500ms`, `1h`, `30m`, `1h30m`, `2d`.
/// Returns value in milliseconds.
fn lex_duration(
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
    initial_num: &str,
) -> Result<Token, LexError> {
    let mut total_ms: i64 = 0;
    let mut current_num: f64 = initial_num.parse().unwrap_or(0.0);

    loop {
        match chars.peek() {
            Some(&(_, 'd')) => {
                chars.next();
                total_ms += (current_num * 86_400_000.0) as i64;
                current_num = 0.0;
            }
            Some(&(_, 'h')) => {
                chars.next();
                total_ms += (current_num * 3_600_000.0) as i64;
                current_num = 0.0;
            }
            Some(&(_, 'm')) => {
                chars.next();
                // Check for 'ms'
                if chars.peek().is_some_and(|&(_, c)| c == 's') {
                    chars.next();
                    total_ms += (current_num) as i64;
                } else {
                    // minutes
                    total_ms += (current_num * 60_000.0) as i64;
                }
                current_num = 0.0;
            }
            Some(&(_, 's')) => {
                chars.next();
                total_ms += (current_num * 1_000.0) as i64;
                current_num = 0.0;
            }
            Some(&(_, c)) if c.is_ascii_digit() => {
                let mut num_str = String::new();
                while chars.peek().is_some_and(|&(_, c)| c.is_ascii_digit()) {
                    num_str.push(chars.next().unwrap().1);
                }
                current_num = num_str.parse().unwrap_or(0.0);
            }
            _ => break,
        }
    }

    Ok(Token::DurationLit(total_ms))
}

fn lex_ident(chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>) -> String {
    let mut ident = String::new();
    while let Some(&(_, c)) = chars.peek() {
        if c.is_ascii_alphanumeric() || c == '_' {
            ident.push(c);
            chars.next();
        } else {
            break;
        }
    }
    ident
}

/// Lexer error with position.
#[derive(Debug)]
pub struct LexError {
    pub offset: usize,
    pub message: String,
}

impl std::fmt::Display for LexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "at position {}: {}", self.offset, self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_simple_comparison() {
        let tokens = tokenize("status >= 500").unwrap();
        assert_eq!(tokens.len(), 3);
        assert_eq!(tokens[0].token, Token::Ident("status".into()));
        assert_eq!(tokens[1].token, Token::Gte);
        assert_eq!(tokens[2].token, Token::IntLit(500));
    }

    #[test]
    fn tokenize_and_expression() {
        let tokens = tokenize("status >= 500 AND latency > 2s").unwrap();
        assert_eq!(tokens.len(), 7);
        assert_eq!(tokens[3].token, Token::And);
        assert_eq!(tokens[6].token, Token::DurationLit(2000));
    }

    #[test]
    fn tokenize_string_literal() {
        let tokens = tokenize(r#"message contains "timeout""#).unwrap();
        assert_eq!(tokens.len(), 3);
        assert_eq!(tokens[0].token, Token::Ident("message".into()));
        assert_eq!(tokens[1].token, Token::Contains);
        assert_eq!(tokens[2].token, Token::StringLit("timeout".into()));
    }

    #[test]
    fn tokenize_duration_variants() {
        assert_eq!(
            tokenize("1h").unwrap()[0].token,
            Token::DurationLit(3_600_000)
        );
        assert_eq!(
            tokenize("30m").unwrap()[0].token,
            Token::DurationLit(1_800_000)
        );
        assert_eq!(tokenize("500ms").unwrap()[0].token, Token::DurationLit(500));
        assert_eq!(
            tokenize("2d").unwrap()[0].token,
            Token::DurationLit(172_800_000)
        );
        assert_eq!(
            tokenize("1h30m").unwrap()[0].token,
            Token::DurationLit(5_400_000)
        );
    }

    #[test]
    fn tokenize_boolean_and_null() {
        let tokens = tokenize("enabled == true AND value != null").unwrap();
        assert_eq!(tokens[2].token, Token::BoolLit(true));
        assert_eq!(tokens[5].token, Token::Neq);
        assert_eq!(tokens[6].token, Token::Null);
    }

    #[test]
    fn tokenize_parenthesized() {
        let tokens = tokenize("(status >= 500 OR status == 0) AND level == \"error\"").unwrap();
        assert_eq!(tokens[0].token, Token::LParen);
        assert_eq!(tokens[4].token, Token::Or);
        assert_eq!(tokens[8].token, Token::RParen);
    }

    #[test]
    fn tokenize_dotted_field() {
        let tokens = tokenize("request.headers.host == \"example.com\"").unwrap();
        assert_eq!(tokens[0].token, Token::Ident("request".into()));
        assert_eq!(tokens[1].token, Token::Dot);
        assert_eq!(tokens[2].token, Token::Ident("headers".into()));
        assert_eq!(tokens[3].token, Token::Dot);
        assert_eq!(tokens[4].token, Token::Ident("host".into()));
    }

    #[test]
    fn unterminated_string() {
        assert!(tokenize(r#"msg == "unterminated"#).is_err());
    }
}
