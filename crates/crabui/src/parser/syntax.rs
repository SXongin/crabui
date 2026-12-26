//! Owned, span-carrying syntax AST and statement parser.

use crate::diagnostics::Span;

use super::lexer::{Token, TokenKind, lex};
use super::{StatementKind, StatementSummary};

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

fn classify(name: &str, expr: &Expr) -> StatementKind {
    if let Expr::Call {
        target: CallTarget::Component(callee),
        ..
    } = expr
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
    fn enter_depth(&mut self) -> Result<(), ParseError> {
        let next = self.depth + 1;
        if self.max_depth > 0 && next > self.max_depth {
            return Err(ParseError::NestingDepth {
                statement_id: self.statement_name.clone(),
                span: self.statement_span,
            });
        }
        self.depth = next;
        Ok(())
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
        let condition = self.parse_or()?;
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

    fn parse_or(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_and()?;
        while self.eat(&TokenKind::OrOr) {
            let right = self.parse_and()?;
            left = Expr::Binary {
                op: BinaryOp::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_equality()?;
        while self.eat(&TokenKind::AndAnd) {
            let right = self.parse_equality()?;
            left = Expr::Binary {
                op: BinaryOp::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_equality(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_comparison()?;
        loop {
            let op = match self.peek_kind() {
                Some(TokenKind::EqEq) => BinaryOp::Equal,
                Some(TokenKind::NotEq) => BinaryOp::NotEqual,
                _ => break,
            };
            self.advance();
            let right = self.parse_comparison()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_additive()?;
        loop {
            let op = match self.peek_kind() {
                Some(TokenKind::Gt) => BinaryOp::Greater,
                Some(TokenKind::Lt) => BinaryOp::Less,
                Some(TokenKind::Ge) => BinaryOp::GreaterEqual,
                Some(TokenKind::Le) => BinaryOp::LessEqual,
                _ => break,
            };
            self.advance();
            let right = self.parse_additive()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = match self.peek_kind() {
                Some(TokenKind::Plus) => BinaryOp::Add,
                Some(TokenKind::Minus) => BinaryOp::Subtract,
                _ => break,
            };
            self.advance();
            let right = self.parse_multiplicative()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek_kind() {
                Some(TokenKind::Star) => BinaryOp::Multiply,
                Some(TokenKind::Slash) => BinaryOp::Divide,
                Some(TokenKind::Percent) => BinaryOp::Remainder,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        if self.eat(&TokenKind::Bang) {
            let expr = self.parse_unary()?;
            return Ok(Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(expr),
            });
        }
        if self.eat(&TokenKind::Minus) {
            let expr = self.parse_unary()?;
            return Ok(Expr::Unary {
                op: UnaryOp::Negate,
                expr: Box::new(expr),
            });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.eat(&TokenKind::Dot) {
                let field = match self.advance() {
                    Some(token) => key_from_token(&token.kind),
                    None => return Err(ParseError::Syntax),
                };
                expr = Expr::Member {
                    object: Box::new(expr),
                    field,
                };
            } else if self.eat(&TokenKind::LBracket) {
                self.enter_depth()?;
                let index = self.parse_expression()?;
                self.expect(&TokenKind::RBracket)?;
                self.leave_depth();
                expr = Expr::Index {
                    object: Box::new(expr),
                    index: Box::new(index),
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let token = self.peek().cloned().ok_or(ParseError::Syntax)?;
        match token.kind {
            TokenKind::Null => {
                self.advance();
                Ok(Expr::Literal(Literal::Null))
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr::Literal(Literal::Bool(true)))
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr::Literal(Literal::Bool(false)))
            }
            TokenKind::Number { value, .. } => {
                self.advance();
                Ok(Expr::Literal(Literal::Number(value)))
            }
            TokenKind::String(value) => {
                self.advance();
                Ok(Expr::Literal(Literal::String(value)))
            }
            TokenKind::InvalidNumber => Err(ParseError::Syntax),
            TokenKind::StateName(name) => {
                self.advance();
                if self.eat(&TokenKind::Assign) {
                    let value = self.parse_expression()?;
                    Ok(Expr::Binding {
                        name,
                        value: Box::new(value),
                    })
                } else {
                    Ok(Expr::Reference {
                        name,
                        span: token.span,
                    })
                }
            }
            TokenKind::Identifier(name) => {
                self.advance();
                if matches!(self.peek_kind(), Some(TokenKind::LParen))
                    && name.starts_with(|ch: char| ch.is_ascii_uppercase())
                {
                    self.advance();
                    self.enter_depth()?;
                    let args = self.parse_arguments(&TokenKind::RParen)?;
                    self.expect(&TokenKind::RParen)?;
                    self.leave_depth();
                    Ok(Expr::Call {
                        target: CallTarget::Component(name),
                        args,
                        span: token.span,
                    })
                } else if matches!(self.peek_kind(), Some(TokenKind::LParen)) {
                    self.advance();
                    self.enter_depth()?;
                    let _discarded = self.parse_arguments(&TokenKind::RParen)?;
                    self.expect(&TokenKind::RParen)?;
                    self.leave_depth();
                    Ok(Expr::Reference {
                        name,
                        span: token.span,
                    })
                } else {
                    Ok(Expr::Reference {
                        name,
                        span: token.span,
                    })
                }
            }
            TokenKind::FunctionName(name) => {
                self.advance();
                self.expect(&TokenKind::LParen)?;
                self.enter_depth()?;
                let args = self.parse_arguments(&TokenKind::RParen)?;
                self.expect(&TokenKind::RParen)?;
                self.leave_depth();
                Ok(Expr::Call {
                    target: CallTarget::Function(name),
                    args,
                    span: token.span,
                })
            }
            TokenKind::LParen => {
                self.advance();
                self.enter_depth()?;
                let expr = self.parse_expression()?;
                self.expect(&TokenKind::RParen)?;
                self.leave_depth();
                Ok(Expr::Group(Box::new(expr)))
            }
            TokenKind::LBracket => {
                self.advance();
                self.enter_depth()?;
                let items = self.parse_arguments(&TokenKind::RBracket)?;
                self.expect(&TokenKind::RBracket)?;
                self.leave_depth();
                Ok(Expr::Array(items))
            }
            TokenKind::LBrace => {
                self.advance();
                self.enter_depth()?;
                let entries = self.parse_object_entries()?;
                self.expect(&TokenKind::RBrace)?;
                self.leave_depth();
                Ok(Expr::Object(entries))
            }
            _ => Err(ParseError::Syntax),
        }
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

fn key_from_token(kind: &TokenKind) -> String {
    match kind {
        TokenKind::Identifier(name) => name.clone(),
        TokenKind::StateName(name) => name.strip_prefix('$').unwrap_or(name).to_owned(),
        TokenKind::String(value) => value.clone(),
        TokenKind::Number { raw, .. } => raw.clone(),
        _ => "?".to_owned(),
    }
}
