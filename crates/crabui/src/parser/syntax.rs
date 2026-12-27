//! Owned, span-carrying syntax AST and statement parser.

use crate::diagnostics::Span;

use super::lexer::{Token, TokenKind, lex};
use super::{StatementKind, StatementSummary, effective_depth_limit};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Literal {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum CallTarget {
    Component(String),
    Function(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UnaryOp {
    Not,
    Negate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BinaryOp {
    Or,
    And,
    Equal,
    NotEqual,
    Greater,
    Less,
    GreaterEqual,
    LessEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Expr {
    Literal(Literal),
    Array(Vec<Expr>),
    Object(Vec<(String, Expr)>),
    Call {
        target: CallTarget,
        args: Vec<Expr>,
        span: Span,
    },
    Reference {
        name: String,
        span: Span,
    },
    Binding {
        name: String,
        value: Box<Expr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Ternary {
        condition: Box<Expr>,
        then_branch: Box<Expr>,
        else_branch: Box<Expr>,
    },
    Member {
        object: Box<Expr>,
        field: String,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
    },
    Group(Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct StatementAst {
    pub(super) name: String,
    pub(super) kind: StatementKind,
    pub(super) expr: Expr,
    pub(super) span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ParseError {
    Syntax,
    NestingDepth { statement_id: String, span: Span },
}

pub(super) fn parse_statement(
    source: &str,
    start: usize,
    end: usize,
    max_nesting_depth: usize,
) -> Result<(StatementSummary, StatementAst), ParseError> {
    let slice = &source[start..end];
    let trimmed = slice.trim();
    if trimmed.is_empty() {
        return Err(ParseError::Syntax);
    }
    let leading = slice.len() - slice.trim_start().len();
    let trimmed_start = start + leading;
    let trimmed_end = trimmed_start + trimmed.len();
    let tokens = lex(source, trimmed_start, trimmed_end);
    let mut parser = Parser {
        tokens,
        index: 0,
        statement_name: String::new(),
        statement_span: Span::new(trimmed_start, trimmed_end),
        max_depth: max_nesting_depth,
        depth: 0,
    };

    let (name, name_span) = match parser.advance() {
        Some(Token {
            kind: TokenKind::Identifier(name) | TokenKind::StateName(name),
            span,
        }) => (name, span),
        _ => return Err(ParseError::Syntax),
    };
    parser.statement_name = name.clone();
    if !matches!(parser.peek_kind(), Some(TokenKind::Assign)) {
        return Err(ParseError::Syntax);
    }
    parser.advance();
    if parser.at_end() {
        return Err(ParseError::Syntax);
    }
    let expr = parser.parse_expression()?;
    if !parser.at_end() {
        return Err(ParseError::Syntax);
    }

    let kind = classify(&name, &expr);
    let span = Span::new(trimmed_start, trimmed_end);
    let summary = StatementSummary {
        name: name.clone(),
        kind,
        span,
    };
    let ast = StatementAst {
        name,
        kind,
        expr,
        span,
    };
    let _ = name_span;
    Ok((summary, ast))
}

fn apply_unary_ops(ops: Vec<UnaryOp>, expr: Expr) -> Expr {
    let mut expr = expr;
    for op in ops.into_iter().rev() {
        expr = Expr::Unary {
            op,
            expr: Box::new(expr),
        };
    }
    expr
}

fn classify(name: &str, expr: &Expr) -> StatementKind {
    let mut inner = expr;
    while let Expr::Group(grouped) = inner {
        inner = grouped;
    }
    if let Expr::Call {
        target: CallTarget::Component(callee),
        ..
    } = inner
    {
        if callee == "Query" {
            return StatementKind::Query;
        }
        if callee == "Mutation" {
            return StatementKind::Mutation;
        }
    }
    if name.starts_with('$') {
        StatementKind::State
    } else {
        StatementKind::Value
    }
}

struct Parser {
    tokens: Vec<Token>,
    index: usize,
    statement_name: String,
    statement_span: Span,
    max_depth: usize,
    depth: usize,
}

impl Parser {
    fn depth_limit(&self) -> usize {
        effective_depth_limit(self.max_depth)
    }

    fn nesting_error(&self) -> ParseError {
        ParseError::NestingDepth {
            statement_id: self.statement_name.clone(),
            span: self.statement_span,
        }
    }

    fn check_depth(&self) -> Result<(), ParseError> {
        if self.depth > self.depth_limit() {
            Err(self.nesting_error())
        } else {
            Ok(())
        }
    }

    fn enter_depth(&mut self) -> Result<(), ParseError> {
        self.depth += 1;
        self.check_depth()
    }

    fn leave_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn at_end(&self) -> bool {
        self.index >= self.tokens.len()
    }

    fn peek_kind(&self) -> Option<&TokenKind> {
        self.tokens.get(self.index).map(|token| &token.kind)
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.index)
    }

    fn advance(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.index).cloned();
        if token.is_some() {
            self.index += 1;
        }
        token
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.peek_kind() == Some(kind) {
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, kind: &TokenKind) -> Result<(), ParseError> {
        if self.eat(kind) {
            Ok(())
        } else {
            Err(ParseError::Syntax)
        }
    }

    fn parse_expression(&mut self) -> Result<Expr, ParseError> {
        self.parse_ternary()
    }

    fn parse_ternary(&mut self) -> Result<Expr, ParseError> {
        let condition = self.parse_binary(1)?;
        self.parse_ternary_tail(condition)
    }

    #[inline(never)]
    fn parse_ternary_tail(&mut self, condition: Expr) -> Result<Expr, ParseError> {
        if self.eat(&TokenKind::Question) {
            self.enter_depth()?;
            let then_branch = self.parse_ternary()?;
            self.expect(&TokenKind::Colon)?;
            let else_branch = self.parse_ternary()?;
            self.leave_depth();
            Ok(Expr::Ternary {
                condition: Box::new(condition),
                then_branch: Box::new(then_branch),
                else_branch: Box::new(else_branch),
            })
        } else {
            Ok(condition)
        }
    }

    fn parse_binary(&mut self, min_precedence: u8) -> Result<Expr, ParseError> {
        let base_depth = self.depth;
        let left = self.parse_unary()?;
        self.parse_binary_tail(base_depth, min_precedence, left)
    }

    #[inline(never)]
    fn parse_binary_tail(
        &mut self,
        base_depth: usize,
        min_precedence: u8,
        mut left: Expr,
    ) -> Result<Expr, ParseError> {
        let mut chain = 0usize;
        while let Some((op, precedence)) = self.peek_kind().and_then(binary_operator) {
            if precedence < min_precedence {
                break;
            }
            self.advance();
            chain += 1;
            self.depth = base_depth + chain;
            self.check_depth()?;
            let right = self.parse_binary(precedence + 1)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        self.depth = base_depth;
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        let base_depth = self.depth;
        let ops = self.parse_unary_prefix()?;
        let expr = self.parse_postfix()?;
        Ok(self.finish_unary(base_depth, ops, expr))
    }

    #[inline(never)]
    fn finish_unary(&mut self, base_depth: usize, ops: Vec<UnaryOp>, expr: Expr) -> Expr {
        self.depth = base_depth;
        apply_unary_ops(ops, expr)
    }

    #[inline(never)]
    fn parse_unary_prefix(&mut self) -> Result<Vec<UnaryOp>, ParseError> {
        let mut ops = Vec::new();
        loop {
            if self.eat(&TokenKind::Bang) {
                ops.push(UnaryOp::Not);
            } else if self.eat(&TokenKind::Minus) {
                ops.push(UnaryOp::Negate);
            } else {
                break;
            }
            self.depth += 1;
            self.check_depth()?;
        }
        Ok(ops)
    }

    fn parse_postfix(&mut self) -> Result<Expr, ParseError> {
        let base_depth = self.depth;
        let expr = self.parse_primary()?;
        self.parse_postfix_tail(base_depth, expr)
    }

    #[inline(never)]
    fn parse_postfix_tail(
        &mut self,
        base_depth: usize,
        mut expr: Expr,
    ) -> Result<Expr, ParseError> {
        let mut chain = 0usize;
        loop {
            if self.eat(&TokenKind::Dot) {
                chain += 1;
                self.depth = base_depth + chain;
                self.check_depth()?;
                let field = match self.advance() {
                    Some(token) => key_from_token(&token.kind),
                    None => return Err(ParseError::Syntax),
                };
                expr = Expr::Member {
                    object: Box::new(expr),
                    field,
                };
            } else if self.eat(&TokenKind::LBracket) {
                chain += 1;
                self.depth = base_depth + chain;
                self.check_depth()?;
                let index = self.parse_expression()?;
                self.expect(&TokenKind::RBracket)?;
                expr = Expr::Index {
                    object: Box::new(expr),
                    index: Box::new(index),
                };
            } else {
                break;
            }
        }
        self.depth = base_depth;
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let token = self.peek().cloned().ok_or(ParseError::Syntax)?;
        let span = token.span;
        match token.kind {
            TokenKind::Null => self.parse_literal_primary(Literal::Null),
            TokenKind::True => self.parse_literal_primary(Literal::Bool(true)),
            TokenKind::False => self.parse_literal_primary(Literal::Bool(false)),
            TokenKind::Number { value, .. } => self.parse_literal_primary(Literal::Number(value)),
            TokenKind::String(value) => self.parse_literal_primary(Literal::String(value)),
            TokenKind::InvalidNumber => Err(ParseError::Syntax),
            TokenKind::StateName(name) => self.parse_state_name_primary(name, span),
            TokenKind::Identifier(name) => self.parse_identifier_primary(name, span),
            TokenKind::FunctionName(name) => self.parse_function_primary(name, span),
            TokenKind::LParen => self.parse_group_primary(),
            TokenKind::LBracket => self.parse_array_primary(),
            TokenKind::LBrace => self.parse_object_primary(),
            _ => Err(ParseError::Syntax),
        }
    }

    #[inline(never)]
    fn parse_literal_primary(&mut self, literal: Literal) -> Result<Expr, ParseError> {
        self.advance();
        Ok(Expr::Literal(literal))
    }

    #[inline(never)]
    fn parse_state_name_primary(&mut self, name: String, span: Span) -> Result<Expr, ParseError> {
        self.advance();
        if self.eat(&TokenKind::Assign) {
            self.enter_depth()?;
            let value = self.parse_expression()?;
            self.leave_depth();
            Ok(Expr::Binding {
                name,
                value: Box::new(value),
            })
        } else {
            Ok(Expr::Reference { name, span })
        }
    }

    #[inline(never)]
    fn parse_identifier_primary(&mut self, name: String, span: Span) -> Result<Expr, ParseError> {
        self.advance();
        if matches!(self.peek_kind(), Some(TokenKind::LParen)) && is_component_call_name(&name) {
            self.advance();
            self.enter_depth()?;
            let args = self.parse_arguments(&TokenKind::RParen)?;
            self.expect(&TokenKind::RParen)?;
            self.leave_depth();
            Ok(Expr::Call {
                target: CallTarget::Component(name),
                args,
                span,
            })
        } else if matches!(self.peek_kind(), Some(TokenKind::LParen)) {
            self.advance();
            self.enter_depth()?;
            let _discarded = self.parse_arguments(&TokenKind::RParen)?;
            self.expect(&TokenKind::RParen)?;
            self.leave_depth();
            Ok(Expr::Reference { name, span })
        } else {
            Ok(Expr::Reference { name, span })
        }
    }

    #[inline(never)]
    fn parse_function_primary(&mut self, name: String, span: Span) -> Result<Expr, ParseError> {
        self.advance();
        self.expect(&TokenKind::LParen)?;
        self.enter_depth()?;
        let args = self.parse_arguments(&TokenKind::RParen)?;
        self.expect(&TokenKind::RParen)?;
        self.leave_depth();
        Ok(Expr::Call {
            target: CallTarget::Function(name),
            args,
            span,
        })
    }

    #[inline(never)]
    fn parse_group_primary(&mut self) -> Result<Expr, ParseError> {
        self.advance();
        self.enter_depth()?;
        let expr = self.parse_expression()?;
        self.finish_group_primary(expr)
    }

    #[inline(never)]
    fn finish_group_primary(&mut self, expr: Expr) -> Result<Expr, ParseError> {
        self.expect(&TokenKind::RParen)?;
        self.leave_depth();
        Ok(Expr::Group(Box::new(expr)))
    }

    #[inline(never)]
    fn parse_array_primary(&mut self) -> Result<Expr, ParseError> {
        self.advance();
        self.enter_depth()?;
        let items = self.parse_arguments(&TokenKind::RBracket)?;
        self.finish_array_primary(items)
    }

    #[inline(never)]
    fn finish_array_primary(&mut self, items: Vec<Expr>) -> Result<Expr, ParseError> {
        self.expect(&TokenKind::RBracket)?;
        self.leave_depth();
        Ok(Expr::Array(items))
    }

    #[inline(never)]
    fn parse_object_primary(&mut self) -> Result<Expr, ParseError> {
        self.advance();
        self.enter_depth()?;
        let entries = self.parse_object_entries()?;
        self.finish_object_primary(entries)
    }

    #[inline(never)]
    fn finish_object_primary(&mut self, entries: Vec<(String, Expr)>) -> Result<Expr, ParseError> {
        self.expect(&TokenKind::RBrace)?;
        self.leave_depth();
        Ok(Expr::Object(entries))
    }

    fn parse_arguments(&mut self, close: &TokenKind) -> Result<Vec<Expr>, ParseError> {
        let mut items = Vec::new();
        loop {
            if self.peek_kind() == Some(close) || self.at_end() {
                break;
            }
            let expr = self.parse_expression()?;
            items.push(expr);
            if self.eat(&TokenKind::Comma) {
                continue;
            }
            if self.peek_kind() == Some(close) {
                break;
            }
        }
        Ok(items)
    }

    fn parse_object_entries(&mut self) -> Result<Vec<(String, Expr)>, ParseError> {
        let mut entries = Vec::new();
        loop {
            if self.peek_kind() == Some(&TokenKind::RBrace) || self.at_end() {
                break;
            }
            let key_token = self.advance().ok_or(ParseError::Syntax)?;
            let key = key_from_token(&key_token.kind);
            self.expect(&TokenKind::Colon)?;
            let value = self.parse_expression()?;
            entries.push((key, value));
            if self.eat(&TokenKind::Comma) {
                continue;
            }
            if self.peek_kind() == Some(&TokenKind::RBrace) {
                break;
            }
        }
        Ok(entries)
    }
}

const NON_COMPONENT_CALL_NAMES: &[&str] = &[
    "Count",
    "First",
    "Last",
    "Sum",
    "Avg",
    "Min",
    "Max",
    "Filter",
    "Sort",
    "Round",
    "Abs",
    "Floor",
    "Ceil",
    "Each",
    "Set",
    "Reset",
    "Run",
    "ToAssistant",
    "OpenUrl",
];

fn is_component_call_name(name: &str) -> bool {
    name.starts_with(|ch: char| ch.is_ascii_uppercase())
        && !NON_COMPONENT_CALL_NAMES.contains(&name)
}

fn binary_operator(kind: &TokenKind) -> Option<(BinaryOp, u8)> {
    match kind {
        TokenKind::OrOr => Some((BinaryOp::Or, 1)),
        TokenKind::AndAnd => Some((BinaryOp::And, 2)),
        TokenKind::EqEq => Some((BinaryOp::Equal, 3)),
        TokenKind::NotEq => Some((BinaryOp::NotEqual, 3)),
        TokenKind::Gt => Some((BinaryOp::Greater, 4)),
        TokenKind::Lt => Some((BinaryOp::Less, 4)),
        TokenKind::Ge => Some((BinaryOp::GreaterEqual, 4)),
        TokenKind::Le => Some((BinaryOp::LessEqual, 4)),
        TokenKind::Plus => Some((BinaryOp::Add, 5)),
        TokenKind::Minus => Some((BinaryOp::Subtract, 5)),
        TokenKind::Star => Some((BinaryOp::Multiply, 6)),
        TokenKind::Slash => Some((BinaryOp::Divide, 6)),
        TokenKind::Percent => Some((BinaryOp::Remainder, 6)),
        _ => None,
    }
}

fn key_from_token(kind: &TokenKind) -> String {
    match kind {
        TokenKind::Identifier(name) => name.clone(),
        TokenKind::StateName(name) => name.strip_prefix('$').unwrap_or(name).to_owned(),
        TokenKind::String(value) => value.clone(),
        TokenKind::Number { raw, .. } => raw.clone(),
        _ => "?".to_owned(),
    }
}
