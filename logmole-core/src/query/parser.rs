//! Recursive descent parser for the query DSL.
//!
//! Produces an AST from a token stream.

use super::ast::{Comparison, Expr, FieldRef, LiteralValue, Operator};
use super::lexer::{SpannedToken, Token};

/// Parse a query string into an AST.
pub fn parse(tokens: &[SpannedToken]) -> Result<Expr, ParseError> {
    let mut parser = Parser::new(tokens);
    let expr = parser.parse_expr()?;

    if parser.pos < tokens.len() {
        return Err(ParseError {
            offset: tokens[parser.pos].offset,
            message: format!("unexpected token: {:?}", tokens[parser.pos].token),
        });
    }

    Ok(expr)
}

struct Parser<'a> {
    tokens: &'a [SpannedToken],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [SpannedToken]) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos).map(|t| &t.token)
    }

    fn advance(&mut self) -> Option<&SpannedToken> {
        let tok = self.tokens.get(self.pos)?;
        self.pos += 1;
        Some(tok)
    }

    fn expect(&mut self, expected: &Token) -> Result<(), ParseError> {
        match self.peek() {
            Some(tok) if tok == expected => {
                self.advance();
                Ok(())
            }
            Some(tok) => Err(ParseError {
                offset: self.tokens[self.pos].offset,
                message: format!("expected {expected:?}, got {tok:?}"),
            }),
            None => Err(ParseError {
                offset: self.tokens.last().map(|t| t.offset + 1).unwrap_or(0),
                message: format!("expected {expected:?}, got end of input"),
            }),
        }
    }

    fn current_offset(&self) -> usize {
        self.tokens
            .get(self.pos)
            .map(|t| t.offset)
            .unwrap_or_else(|| self.tokens.last().map(|t| t.offset + 1).unwrap_or(0))
    }

    /// expr = or_expr
    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        self.parse_or_expr()
    }

    /// or_expr = and_expr ("OR" and_expr)*
    fn parse_or_expr(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_and_expr()?;
        while self.peek() == Some(&Token::Or) {
            self.advance();
            let right = self.parse_and_expr()?;
            left = Expr::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    /// and_expr = not_expr ("AND" not_expr)*
    fn parse_and_expr(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_not_expr()?;
        while self.peek() == Some(&Token::And) {
            self.advance();
            let right = self.parse_not_expr()?;
            left = Expr::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    /// not_expr = "NOT" atom | atom
    fn parse_not_expr(&mut self) -> Result<Expr, ParseError> {
        if self.peek() == Some(&Token::Not) {
            self.advance();
            let expr = self.parse_atom()?;
            Ok(Expr::Not(Box::new(expr)))
        } else {
            self.parse_atom()
        }
    }

    /// atom = comparison | "(" expr ")"
    fn parse_atom(&mut self) -> Result<Expr, ParseError> {
        if self.peek() == Some(&Token::LParen) {
            self.advance();
            let expr = self.parse_expr()?;
            self.expect(&Token::RParen)?;
            Ok(expr)
        } else {
            self.parse_comparison()
        }
    }

    /// comparison = field_ref operator value
    fn parse_comparison(&mut self) -> Result<Expr, ParseError> {
        let field = self.parse_field_ref()?;
        let op = self.parse_operator()?;
        let value = self.parse_value()?;
        Ok(Expr::Comparison(Comparison { field, op, value }))
    }

    /// field_ref = IDENT ("." IDENT)*
    fn parse_field_ref(&mut self) -> Result<FieldRef, ParseError> {
        let mut parts = Vec::new();

        match self.peek() {
            Some(Token::Ident(_)) => {
                if let Some(SpannedToken {
                    token: Token::Ident(name),
                    ..
                }) = self.advance()
                {
                    parts.push(name.clone());
                }
            }
            _ => {
                return Err(ParseError {
                    offset: self.current_offset(),
                    message: "expected field name".to_string(),
                });
            }
        }

        while self.peek() == Some(&Token::Dot) {
            self.advance(); // consume dot
            match self.peek() {
                Some(Token::Ident(_)) => {
                    if let Some(SpannedToken {
                        token: Token::Ident(name),
                        ..
                    }) = self.advance()
                    {
                        parts.push(name.clone());
                    }
                }
                _ => {
                    return Err(ParseError {
                        offset: self.current_offset(),
                        message: "expected field name after '.'".to_string(),
                    });
                }
            }
        }

        Ok(FieldRef { parts })
    }

    fn parse_operator(&mut self) -> Result<Operator, ParseError> {
        let offset = self.current_offset();
        match self.peek().cloned() {
            Some(Token::Gte) => {
                self.advance();
                Ok(Operator::Gte)
            }
            Some(Token::Lte) => {
                self.advance();
                Ok(Operator::Lte)
            }
            Some(Token::Gt) => {
                self.advance();
                Ok(Operator::Gt)
            }
            Some(Token::Lt) => {
                self.advance();
                Ok(Operator::Lt)
            }
            Some(Token::Eq) => {
                self.advance();
                Ok(Operator::Eq)
            }
            Some(Token::Neq) => {
                self.advance();
                Ok(Operator::Neq)
            }
            Some(Token::Contains) => {
                self.advance();
                Ok(Operator::Contains)
            }
            Some(Token::Matches) => {
                self.advance();
                Ok(Operator::Matches)
            }
            Some(tok) => Err(ParseError {
                offset,
                message: format!("expected operator, got {tok:?}"),
            }),
            None => Err(ParseError {
                offset,
                message: "expected operator, got end of input".to_string(),
            }),
        }
    }

    fn parse_value(&mut self) -> Result<LiteralValue, ParseError> {
        let offset = self.current_offset();
        match self.peek().cloned() {
            Some(Token::StringLit(s)) => {
                self.advance();
                Ok(LiteralValue::String(s))
            }
            Some(Token::IntLit(i)) => {
                self.advance();
                Ok(LiteralValue::Int(i))
            }
            Some(Token::FloatLit(f)) => {
                self.advance();
                Ok(LiteralValue::Float(f))
            }
            Some(Token::DurationLit(ms)) => {
                self.advance();
                Ok(LiteralValue::Duration(ms))
            }
            Some(Token::BoolLit(b)) => {
                self.advance();
                Ok(LiteralValue::Bool(b))
            }
            Some(Token::Null) => {
                self.advance();
                Ok(LiteralValue::Null)
            }
            Some(Token::Ident(s)) => {
                // Allow unquoted string values (e.g., level == error)
                self.advance();
                Ok(LiteralValue::String(s))
            }
            Some(tok) => Err(ParseError {
                offset,
                message: format!("expected value, got {tok:?}"),
            }),
            None => Err(ParseError {
                offset,
                message: "expected value, got end of input".to_string(),
            }),
        }
    }
}

/// Parse error with position.
#[derive(Debug)]
pub struct ParseError {
    pub offset: usize,
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "at position {}: {}", self.offset, self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::lexer::tokenize;

    fn parse_query(input: &str) -> Result<Expr, String> {
        let tokens = tokenize(input).map_err(|e| e.to_string())?;
        parse(&tokens).map_err(|e| e.to_string())
    }

    #[test]
    fn parse_simple_comparison() {
        let expr = parse_query("status >= 500").unwrap();
        match expr {
            Expr::Comparison(c) => {
                assert_eq!(c.field.name(), "status");
                assert_eq!(c.op, Operator::Gte);
                assert_eq!(c.value, LiteralValue::Int(500));
            }
            _ => panic!("expected Comparison"),
        }
    }

    #[test]
    fn parse_and_expression() {
        let expr = parse_query("status >= 500 AND latency > 2s").unwrap();
        match expr {
            Expr::And(left, right) => {
                assert!(matches!(*left, Expr::Comparison(_)));
                if let Expr::Comparison(c) = *right {
                    assert_eq!(c.value, LiteralValue::Duration(2000));
                }
            }
            _ => panic!("expected And"),
        }
    }

    #[test]
    fn parse_or_expression() {
        let expr = parse_query("status == 404 OR status == 500").unwrap();
        assert!(matches!(expr, Expr::Or(_, _)));
    }

    #[test]
    fn parse_not_expression() {
        let expr = parse_query("NOT level == \"debug\"").unwrap();
        assert!(matches!(expr, Expr::Not(_)));
    }

    #[test]
    fn parse_parenthesized() {
        let expr = parse_query("(status >= 500 OR status == 0) AND level == \"error\"").unwrap();
        match expr {
            Expr::And(left, _) => {
                assert!(matches!(*left, Expr::Or(_, _)));
            }
            _ => panic!("expected And with Or on left"),
        }
    }

    #[test]
    fn parse_contains_operator() {
        let expr = parse_query(r#"message contains "timeout""#).unwrap();
        if let Expr::Comparison(c) = expr {
            assert_eq!(c.op, Operator::Contains);
            assert_eq!(c.value, LiteralValue::String("timeout".into()));
        } else {
            panic!("expected Comparison");
        }
    }

    #[test]
    fn parse_dotted_field() {
        let expr = parse_query("request.method == \"GET\"").unwrap();
        if let Expr::Comparison(c) = expr {
            assert_eq!(c.field.parts, vec!["request", "method"]);
        } else {
            panic!("expected Comparison");
        }
    }

    #[test]
    fn parse_null_comparison() {
        let expr = parse_query("field == null").unwrap();
        if let Expr::Comparison(c) = expr {
            assert_eq!(c.value, LiteralValue::Null);
        } else {
            panic!("expected Comparison");
        }
    }

    #[test]
    fn parse_unquoted_string_value() {
        let expr = parse_query("level == error").unwrap();
        if let Expr::Comparison(c) = expr {
            assert_eq!(c.value, LiteralValue::String("error".into()));
        } else {
            panic!("expected Comparison");
        }
    }

    #[test]
    fn parse_error_on_invalid() {
        assert!(parse_query(">=").is_err());
        assert!(parse_query("status >=").is_err());
        assert!(parse_query("AND").is_err());
    }
}
