//! AST node types for the query DSL.
//!
//! Grammar:
//! ```text
//! expr       = or_expr
//! or_expr    = and_expr ("OR" and_expr)*
//! and_expr   = not_expr ("AND" not_expr)*
//! not_expr   = "NOT" atom | atom
//! atom       = comparison | "(" expr ")"
//! comparison = field_ref operator value
//! field_ref  = IDENT ("." IDENT)*
//! operator   = ">=" | "<=" | ">" | "<" | "==" | "!=" | "contains" | "matches"
//! value      = STRING | NUMBER | DURATION | BOOL | "null"
//! ```

/// A parsed query expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// `left AND right`
    And(Box<Expr>, Box<Expr>),
    /// `left OR right`
    Or(Box<Expr>, Box<Expr>),
    /// `NOT expr`
    Not(Box<Expr>),
    /// `field op value`
    Comparison(Comparison),
}

/// A single field comparison: `field op value`.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    pub field: FieldRef,
    pub op: Operator,
    pub value: LiteralValue,
}

/// A dotted field reference: `status` or `request.headers.content_type`.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldRef {
    pub parts: Vec<String>,
}

impl FieldRef {
    /// The simple field name (first part).
    pub fn name(&self) -> &str {
        &self.parts[0]
    }

    /// Whether this is a simple (non-dotted) reference.
    pub fn is_simple(&self) -> bool {
        self.parts.len() == 1
    }
}

impl std::fmt::Display for FieldRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.parts.join("."))
    }
}

/// Comparison operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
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
    /// `contains` (substring match)
    Contains,
    /// `matches` (regex match)
    Matches,
}

impl std::fmt::Display for Operator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gte => write!(f, ">="),
            Self::Lte => write!(f, "<="),
            Self::Gt => write!(f, ">"),
            Self::Lt => write!(f, "<"),
            Self::Eq => write!(f, "=="),
            Self::Neq => write!(f, "!="),
            Self::Contains => write!(f, "contains"),
            Self::Matches => write!(f, "matches"),
        }
    }
}

/// A literal value in a comparison.
#[derive(Debug, Clone, PartialEq)]
pub enum LiteralValue {
    String(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    /// Duration in milliseconds (e.g., `2s` = 2000, `500ms` = 500).
    Duration(i64),
    Null,
}
