//! OpenUI 1.0 source preparation, parsing, and program snapshots.
//!
//! The parser accepts raw or marked OpenUI text, prepares it according to
//! `language.md` §1.2, splits statements with the shared boundary rules, and
//! returns a read-only [`ProgramSnapshot`]. The lexer, statement scanner,
//! syntax AST, and analysis internals stay private.

mod boundary;
mod eval;
mod evaluated;
mod lexer;
mod source;
mod syntax;

use crate::diagnostics::{Diagnostic, DiagnosticSource, Span, codes};
use crate::library::ValidatedLibrary;
use crate::limits::Limits;
use crate::value::Object;

pub use evaluated::{
    ActionCall, Binding, ComponentInstance, EvaluatedAction, EvaluatedProp, EvaluatedTree,
    InstancePath, Node,
};

/// The kind of an OpenUI statement, classified in `language.md` §2.1 order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatementKind {
    /// A `Query(...)` statement.
    Query,
    /// A `Mutation(...)` statement.
    Mutation,
    /// A state declaration whose name starts with `$`.
    State,
    /// Any other value statement.
    Value,
}

/// Lightweight metadata for one parsed statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementSummary {
    /// Statement name, including a leading `$` for state-named statements.
    pub name: String,
    /// Statement kind classified by `language.md` §2.1.
    pub kind: StatementKind,
    /// UTF-8 byte range of the statement in the original source text.
    pub span: Span,
}

impl StatementSummary {
    /// Statement name, including a leading `$` for state-named statements.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Statement kind classified by `language.md` §2.1.
    pub fn kind(&self) -> StatementKind {
        self.kind
    }

    /// UTF-8 byte range of the statement in the original source text.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// The immutable result of parsing one OpenUI program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramSnapshot {
    statements: Vec<StatementSummary>,
    diagnostics: Vec<Diagnostic>,
    entry: Option<String>,
    unresolved: Vec<String>,
    orphans: Vec<String>,
    incomplete: bool,
    evaluated_tree: EvaluatedTree,
    state_defaults: Object,
}

impl ProgramSnapshot {
    /// Statement metadata in source order, including duplicate names.
    pub fn statements(&self) -> &[StatementSummary] {
        &self.statements
    }

    /// Parser diagnostics in deterministic source order.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Returns `true` when the program contains no statements.
    pub fn is_empty(&self) -> bool {
        self.statements.is_empty()
    }

    /// Entry statement name selected per `language.md` §2.2, when chosen.
    pub fn entry(&self) -> Option<&str> {
        self.entry.as_deref()
    }

    /// Unresolved reference names in deterministic discovery order.
    pub fn unresolved(&self) -> &[String] {
        &self.unresolved
    }

    /// Orphan value-statement names in source order.
    pub fn orphans(&self) -> &[String] {
        &self.orphans
    }

    /// Whether parsing ended inside an unclosed string or bracket.
    pub fn is_incomplete(&self) -> bool {
        self.incomplete
    }

    /// Read-only evaluated program tree.
    pub fn evaluated_tree(&self) -> &EvaluatedTree {
        &self.evaluated_tree
    }

    /// State defaults in deterministic insertion order.
    pub fn state_defaults(&self) -> &Object {
        &self.state_defaults
    }
}

/// Parses an OpenUI program against a validated library using default limits.
pub fn parse(source: &str, library: &ValidatedLibrary) -> ProgramSnapshot {
    parse_with(source, library, &Limits::default())
}

/// Parses an OpenUI program against a validated library with explicit limits.
pub fn parse_with(source: &str, library: &ValidatedLibrary, _limits: &Limits) -> ProgramSnapshot {
    let prepared = source::prepare(source);
    if prepared.text.is_empty() {
        return ProgramSnapshot {
            statements: Vec::new(),
            diagnostics: Vec::new(),
            entry: None,
            unresolved: Vec::new(),
            orphans: Vec::new(),
            incomplete: false,
            evaluated_tree: EvaluatedTree::default(),
            state_defaults: Object::new(),
        };
    }
    let scan = boundary::scan(&prepared.text);
    let mut statements = Vec::new();
    let mut asts = Vec::new();
    for chunk in scan.chunks {
        if let Ok((mut summary, ast)) =
            syntax::parse_statement(&prepared.text, chunk.start, chunk.end)
        {
            summary.span = prepared.span(summary.span.start, summary.span.end);
            statements.push(summary);
            asts.push(ast);
        }
    }
    if statements.is_empty() {
        return ProgramSnapshot {
            statements,
            diagnostics: vec![Diagnostic::new(
                DiagnosticSource::Parser,
                codes::PARSE_FAILED,
                "response contains text but yielded no statements",
            )],
            entry: None,
            unresolved: Vec::new(),
            orphans: Vec::new(),
            incomplete: scan.incomplete,
            evaluated_tree: EvaluatedTree::default(),
            state_defaults: Object::new(),
        };
    }
    let evaluation = eval::analyze(&asts, library);
    ProgramSnapshot {
        statements,
        diagnostics: evaluation.diagnostics,
        entry: evaluation.entry,
        unresolved: evaluation.unresolved,
        orphans: evaluation.orphans,
        incomplete: scan.incomplete,
        evaluated_tree: evaluation.tree,
        state_defaults: evaluation.state_defaults,
    }
}
