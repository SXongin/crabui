//! OpenUI 1.0 source preparation, parsing, program snapshots, and editing.
//!
//! The parser accepts raw or marked OpenUI text, prepares it according to
//! `language.md` §1.2, splits statements with the shared boundary rules, and
//! returns a read-only [`ProgramSnapshot`]. Incremental edit-mode replies merge
//! through [`merge_statements`] into a span-preserving [`MergeResult`]. The
//! lexer, statement scanner, syntax AST, and analysis internals stay private.

mod boundary;
mod builtins;
mod custom;
mod editing;
mod eval;
mod evaluated;
mod lexer;
mod ops;
mod source;
mod stream;
mod syntax;
mod validate;

use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;

use crate::diagnostics::{Diagnostic, DiagnosticSource, Span, codes};
use crate::library::ValidatedLibrary;
use crate::limits::Limits;
use crate::value::Object;

/// Inherent stack-safety ceiling for nesting and traversal (ADR 0007
/// amendment). It applies when a host disables the configured nesting limit
/// and caps configured limits above it.
pub(super) const HARD_DEPTH_CEILING: usize = 128;

/// Hard ceiling for nested evaluator frames, derived from [`HARD_DEPTH_CEILING`].
pub(super) const HARD_EVAL_DEPTH_CEILING: usize = HARD_DEPTH_CEILING * 2;

pub(super) fn effective_depth_limit(configured: usize) -> usize {
    if configured == 0 {
        HARD_DEPTH_CEILING
    } else {
        configured.min(HARD_DEPTH_CEILING)
    }
}

pub(super) fn nesting_limit_message(configured: usize, subject: &str) -> String {
    let effective = effective_depth_limit(configured);
    if configured == 0 || configured > HARD_DEPTH_CEILING {
        format!("{subject} exceeds stack-safety ceiling of {effective}")
    } else {
        format!("{subject} exceeds limit of {effective}")
    }
}

/// Formats a finite number using ECMA-262 `Number::toString`.
pub(crate) fn format_number(value: f64) -> String {
    ops::number_to_string(value)
}

pub use custom::{CustomFunction, CustomFunctionError, CustomFunctions};
pub(crate) use editing::merge_statements_with_options;
pub use editing::{MergeResult, merge_statements};
pub(crate) use eval::{
    ActionPlan, ActionStep, EvalBudget, EvalState, MutationStatement, QueryStatement,
    RuntimeProgram,
};
pub use evaluated::{
    ActionCall, Binding, ComponentInstance, EvaluatedAction, EvaluatedProp, EvaluatedTree,
    InstancePath, Node,
};
pub use stream::{StreamParser, StreamSnapshot};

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
#[derive(Debug, Clone)]
pub struct ProgramSnapshot {
    statements: Vec<StatementSummary>,
    diagnostics: Vec<Diagnostic>,
    entry: Option<String>,
    unresolved: Vec<String>,
    orphans: Vec<String>,
    incomplete: bool,
    evaluated_tree: EvaluatedTree,
    state_defaults: Object,
    runtime_program: Arc<RuntimeProgram>,
    eval_step_limit_exceeded: bool,
}

impl PartialEq for ProgramSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.statements == other.statements
            && self.diagnostics == other.diagnostics
            && self.entry == other.entry
            && self.unresolved == other.unresolved
            && self.orphans == other.orphans
            && self.incomplete == other.incomplete
            && self.evaluated_tree == other.evaluated_tree
            && self.state_defaults == other.state_defaults
            && self.eval_step_limit_exceeded == other.eval_step_limit_exceeded
    }
}

impl Eq for ProgramSnapshot {}

impl ProgramSnapshot {
    /// Crate-private compiled action plans and statement ASTs for runtime use.
    pub(crate) fn runtime_program(&self) -> &Arc<RuntimeProgram> {
        &self.runtime_program
    }

    /// Statement metadata in source order, including duplicate names.
    pub fn statements(&self) -> &[StatementSummary] {
        &self.statements
    }

    /// Parser diagnostics in deterministic source order.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Whether evaluation aborted at the evaluation-step limit, leaving no
    /// partial tree for the revision.
    pub(crate) fn eval_step_limit_exceeded(&self) -> bool {
        self.eval_step_limit_exceeded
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
///
/// Host-supplied custom functions are not registered, so calls to declared
/// custom functions evaluate to null and produce no error. Use
/// [`parse_with_functions`] to supply implementations.
pub fn parse(source: &str, library: &ValidatedLibrary) -> ProgramSnapshot {
    parse_with(source, library, &Limits::default())
}

/// Parses an OpenUI program against a validated library with explicit limits.
///
/// Parser-internal failures are contained as a fatal `parse-exception`
/// diagnostic instead of unwinding to the caller.
pub fn parse_with(source: &str, library: &ValidatedLibrary, limits: &Limits) -> ProgramSnapshot {
    parse_with_functions_and_limits(source, library, &CustomFunctions::new(), limits)
}

/// Parses and evaluates an OpenUI program with host-supplied custom functions
/// using default limits.
///
/// The pure evaluation step resolves built-ins first, then actions, then
/// declared custom functions registered in `functions`. Evaluation never
/// invokes host functions from [`parse`] or [`parse_with`].
pub fn parse_with_functions(
    source: &str,
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
) -> ProgramSnapshot {
    parse_with_functions_and_limits(source, library, functions, &Limits::default())
}

/// Parses and evaluates an OpenUI program with host-supplied custom functions
/// and explicit limits.
///
/// Parser-internal failures are contained as a fatal `parse-exception`
/// diagnostic instead of unwinding to the caller. Host function failures and
/// invalid returns are contained as `runtime-error` diagnostics.
pub fn parse_with_functions_and_limits(
    source: &str,
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
    limits: &Limits,
) -> ProgramSnapshot {
    parse_with_state_and_limits(source, library, functions, limits, &EvalState::default())
}

pub(crate) fn parse_with_state_and_limits(
    source: &str,
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
    limits: &Limits,
    state: &EvalState,
) -> ProgramSnapshot {
    let mut budget = eval::EvalBudget::new(limits);
    parse_with_state_and_limits_and_budget(source, library, functions, limits, state, &mut budget)
}

pub(crate) fn parse_with_state_and_limits_and_budget(
    source: &str,
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
    limits: &Limits,
    state: &EvalState,
    budget: &mut eval::EvalBudget,
) -> ProgramSnapshot {
    contain_parser_failure(
        || parse_with_inner(source, library, functions, limits, state, budget),
        &state.values,
    )
}

fn parse_with_inner(
    source: &str,
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
    limits: &Limits,
    state: &EvalState,
    budget: &mut eval::EvalBudget,
) -> ProgramSnapshot {
    let max_source_bytes = limits.max_source_bytes();
    if max_source_bytes > 0 && source.len() > max_source_bytes {
        return fatal_limit_snapshot(
            format!("source exceeds limit of {max_source_bytes} bytes"),
            false,
            &state.values,
        );
    }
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
            state_defaults: state.values.clone(),
            runtime_program: Arc::new(RuntimeProgram::default()),
            eval_step_limit_exceeded: false,
        };
    }
    let scan = boundary::scan(&prepared.text);
    let max_statements = limits.max_statements();
    let max_nesting_depth = limits.max_nesting_depth();
    let mut statements = Vec::new();
    let mut asts = Vec::new();
    let mut diagnostics = Vec::new();
    let chunk_count = scan.chunks.len();
    for (index, chunk) in scan.chunks.into_iter().enumerate() {
        let allow_implicit_close = index + 1 == chunk_count && chunk.end == prepared.text.len();
        match parse_chunk(
            &prepared.text,
            chunk.start,
            chunk.end,
            max_nesting_depth,
            allow_implicit_close,
        ) {
            Ok(parsed) => {
                let mut summary = parsed.summary;
                summary.span = prepared.span(summary.span.start, summary.span.end);
                statements.push(summary);
                asts.push(parsed.ast);
                if max_statements > 0 && statements.len() > max_statements {
                    return fatal_limit_snapshot(
                        format!("statement count exceeds limit of {max_statements}"),
                        scan.incomplete,
                        &state.values,
                    );
                }
            }
            Err(ChunkParseError::Syntax) => {}
            Err(ChunkParseError::NestingDepth { statement_id, span }) => {
                let mapped = prepared.span(span.start, span.end);
                let message = nesting_limit_message(max_nesting_depth, "statement nesting");
                diagnostics.push(
                    Diagnostic::new(DiagnosticSource::Parser, codes::LIMIT_EXCEEDED, message)
                        .with_statement_id(statement_id)
                        .with_span(mapped),
                );
            }
        }
    }
    if statements.is_empty() {
        diagnostics.push(Diagnostic::new(
            DiagnosticSource::Parser,
            codes::PARSE_FAILED,
            "response contains text but yielded no statements",
        ));
        return ProgramSnapshot {
            statements,
            diagnostics,
            entry: None,
            unresolved: Vec::new(),
            orphans: Vec::new(),
            incomplete: scan.incomplete,
            evaluated_tree: EvaluatedTree::default(),
            state_defaults: state.values.clone(),
            runtime_program: Arc::new(RuntimeProgram::default()),
            eval_step_limit_exceeded: false,
        };
    }
    let ast_refs: Vec<&syntax::StatementAst> = asts.iter().collect();
    let evaluation = eval::analyze_staged(
        &ast_refs,
        library,
        functions,
        max_nesting_depth,
        budget,
        eval::AnalysisStage::Batch,
        state,
    );
    diagnostics.extend(evaluation.diagnostics);
    ProgramSnapshot {
        statements,
        diagnostics,
        entry: evaluation.entry,
        unresolved: evaluation.unresolved,
        orphans: evaluation.orphans,
        incomplete: scan.incomplete,
        evaluated_tree: evaluation.tree,
        state_defaults: evaluation.state_defaults,
        runtime_program: Arc::new(evaluation.runtime_program),
        eval_step_limit_exceeded: evaluation.eval_step_limit_exceeded,
    }
}

pub(in crate::parser) struct ParsedChunk {
    pub(super) summary: StatementSummary,
    pub(super) ast: syntax::StatementAst,
}

pub(in crate::parser) enum ChunkParseError {
    Syntax,
    NestingDepth { statement_id: String, span: Span },
}

pub(in crate::parser) fn parse_chunk(
    prepared_text: &str,
    start: usize,
    end: usize,
    max_nesting_depth: usize,
    allow_implicit_close: bool,
) -> Result<ParsedChunk, ChunkParseError> {
    if allow_implicit_close {
        let slice = &prepared_text[start..end];
        let closing = boundary::implicit_close(slice);
        if closing.needed {
            let closed = format!("{slice}{}", closing.suffix);
            let original_len = slice.len();
            match syntax::parse_statement(&closed, 0, closed.len(), max_nesting_depth) {
                Ok((mut summary, mut ast)) => {
                    let clamp = |span: Span| {
                        let span_end = span.end.min(original_len);
                        let span_start = span.start.min(span_end);
                        Span::new(start + span_start, start + span_end)
                    };
                    summary.span = clamp(summary.span);
                    ast.span = clamp(ast.span);
                    return Ok(ParsedChunk { summary, ast });
                }
                Err(syntax::ParseError::Syntax) => return Err(ChunkParseError::Syntax),
                Err(syntax::ParseError::NestingDepth { statement_id, span }) => {
                    let span_end = span.end.min(original_len);
                    let span_start = span.start.min(span_end);
                    return Err(ChunkParseError::NestingDepth {
                        statement_id,
                        span: Span::new(start + span_start, start + span_end),
                    });
                }
            }
        }
    }
    match syntax::parse_statement(prepared_text, start, end, max_nesting_depth) {
        Ok((summary, ast)) => Ok(ParsedChunk { summary, ast }),
        Err(syntax::ParseError::Syntax) => Err(ChunkParseError::Syntax),
        Err(syntax::ParseError::NestingDepth { statement_id, span }) => {
            Err(ChunkParseError::NestingDepth { statement_id, span })
        }
    }
}

fn fatal_limit_snapshot(
    message: String,
    incomplete: bool,
    state_defaults: &Object,
) -> ProgramSnapshot {
    ProgramSnapshot {
        statements: Vec::new(),
        diagnostics: vec![Diagnostic::new(
            DiagnosticSource::Parser,
            codes::LIMIT_EXCEEDED,
            message,
        )],
        entry: None,
        unresolved: Vec::new(),
        orphans: Vec::new(),
        incomplete,
        evaluated_tree: EvaluatedTree::default(),
        state_defaults: state_defaults.clone(),
        runtime_program: Arc::new(RuntimeProgram::default()),
        eval_step_limit_exceeded: false,
    }
}

fn contain_parser_failure(
    parse: impl FnOnce() -> ProgramSnapshot,
    state_defaults: &Object,
) -> ProgramSnapshot {
    match panic::catch_unwind(AssertUnwindSafe(parse)) {
        Ok(snapshot) => snapshot,
        Err(_) => ProgramSnapshot {
            statements: Vec::new(),
            diagnostics: vec![Diagnostic::new(
                DiagnosticSource::Parser,
                codes::PARSE_EXCEPTION,
                "parser failed internally",
            )],
            entry: None,
            unresolved: Vec::new(),
            orphans: Vec::new(),
            incomplete: false,
            evaluated_tree: EvaluatedTree::default(),
            state_defaults: state_defaults.clone(),
            runtime_program: Arc::new(RuntimeProgram::default()),
            eval_step_limit_exceeded: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_panics_are_contained_as_parse_exception() {
        let snapshot = contain_parser_failure(
            || -> ProgramSnapshot { panic!("internal parser failure") },
            &Object::new(),
        );
        assert!(snapshot.is_empty());
        assert!(snapshot.evaluated_tree().root().is_none());
        assert_eq!(snapshot.diagnostics().len(), 1);
        assert_eq!(snapshot.diagnostics()[0].source(), DiagnosticSource::Parser);
        assert_eq!(snapshot.diagnostics()[0].code(), codes::PARSE_EXCEPTION);
        assert_eq!(snapshot.diagnostics()[0].severity(), None);
    }
}
