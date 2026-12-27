//! Stateful streaming parser over the shared statement-boundary scanner.

use crate::diagnostics::{Diagnostic, DiagnosticSource, Span, codes};
use crate::library::ValidatedLibrary;
use crate::limits::Limits;

use super::boundary;
use super::{CustomFunctions, EvalState, ProgramSnapshot, StatementSummary, eval, source, syntax};

#[derive(Debug, Clone)]
pub(crate) struct CachedStatement {
    pub(super) summary: StatementSummary,
    pub(super) ast: syntax::StatementAst,
}

#[derive(Debug, Clone)]
struct CachedDiagnostic {
    statement_id: String,
    span: Span,
    message: String,
}

/// A snapshot after one streamed chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamSnapshot {
    program: ProgramSnapshot,
    is_incomplete: bool,
    has_implicit_close: bool,
}

impl StreamSnapshot {
    /// Program view for the text received so far.
    pub fn program(&self) -> &ProgramSnapshot {
        &self.program
    }

    /// Whether the accumulated source ends inside an unclosed string or bracket.
    pub fn is_incomplete(&self) -> bool {
        self.is_incomplete
    }

    /// Whether the pending tail needed implicit closing in this snapshot.
    pub fn has_implicit_close(&self) -> bool {
        self.has_implicit_close
    }
}

/// Stateful parser accepting OpenUI source a chunk at a time.
#[derive(Debug)]
pub struct StreamParser {
    library: ValidatedLibrary,
    limits: Limits,
    functions: CustomFunctions,
    state: EvalState,
    source: String,
    completed: Vec<CachedStatement>,
    completed_diagnostics: Vec<CachedDiagnostic>,
    completed_prefix: String,
    latched: Option<StreamSnapshot>,
}

impl StreamParser {
    /// Creates a streaming parser with default limits and an empty custom
    /// function registry.
    pub fn new(library: &ValidatedLibrary) -> Self {
        Self::with_limits_and_functions(library, &Limits::default(), &CustomFunctions::new())
    }

    /// Creates a streaming parser with explicit limits and an empty custom
    /// function registry.
    pub fn with_limits(library: &ValidatedLibrary, limits: &Limits) -> Self {
        Self::with_limits_and_functions(library, limits, &CustomFunctions::new())
    }

    /// Creates a streaming parser with host-supplied custom functions and
    /// default limits.
    ///
    /// Staged snapshots evaluate declared custom functions through `functions`
    /// exactly as batch evaluation does, and [`StreamParser::finish`] re-parses
    /// with the same registry.
    pub fn with_functions(library: &ValidatedLibrary, functions: &CustomFunctions) -> Self {
        Self::with_limits_and_functions(library, &Limits::default(), functions)
    }

    /// Creates a streaming parser with explicit limits and host-supplied
    /// custom functions.
    ///
    /// Staged snapshots evaluate declared custom functions through `functions`
    /// exactly as batch evaluation does, and [`StreamParser::finish`] re-parses
    /// with the same registry.
    pub fn with_limits_and_functions(
        library: &ValidatedLibrary,
        limits: &Limits,
        functions: &CustomFunctions,
    ) -> Self {
        Self {
            library: library.clone(),
            limits: limits.clone(),
            functions: functions.clone(),
            state: EvalState::default(),
            source: String::new(),
            completed: Vec::new(),
            completed_diagnostics: Vec::new(),
            completed_prefix: String::new(),
            latched: None,
        }
    }

    pub(crate) fn set_runtime_state(&mut self, state: EvalState) {
        self.state = state;
    }

    /// Returns the accumulated raw source text received so far.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Returns the accumulated raw source text received so far.
    ///
    /// Alias for [`StreamParser::source`].
    pub fn accumulated_source(&self) -> &str {
        &self.source
    }

    /// Appends one chunk and returns the resulting snapshot.
    pub fn push(&mut self, chunk: &str) -> StreamSnapshot {
        if let Some(snapshot) = &self.latched {
            return snapshot.clone();
        }
        let max_source_bytes = self.limits.max_source_bytes();
        if max_source_bytes > 0 && self.source.len().saturating_add(chunk.len()) > max_source_bytes
        {
            let snapshot = StreamSnapshot {
                program: super::fatal_limit_snapshot(
                    format!("source exceeds limit of {max_source_bytes} bytes"),
                    false,
                    &self.state.values,
                ),
                is_incomplete: false,
                has_implicit_close: false,
            };
            self.latched = Some(snapshot.clone());
            return snapshot;
        }
        self.source.push_str(chunk);
        self.snapshot()
    }

    /// Ends the stream and returns the batch-equivalent program snapshot.
    pub fn finish(self) -> ProgramSnapshot {
        let mut budget = eval::EvalBudget::new(&self.limits);
        self.finish_with_budget(&mut budget)
    }

    /// Ends the stream using a caller-owned evaluation-step budget so the
    /// finalized evaluation shares its limit with the promotion that follows.
    pub(crate) fn finish_with_budget(self, budget: &mut eval::EvalBudget) -> ProgramSnapshot {
        if let Some(snapshot) = self.latched {
            return snapshot.program;
        }
        let mut state = self.state;
        let pristine_keys: Vec<String> = state.pristine.iter().cloned().collect();
        for key in pristine_keys {
            state.values.remove(&key);
        }
        state.pristine.clear();
        super::parse_with_state_and_limits_and_budget(
            &self.source,
            &self.library,
            &self.functions,
            &self.limits,
            &state,
            budget,
        )
    }

    fn snapshot(&mut self) -> StreamSnapshot {
        let prepared = source::prepare(&self.source);
        if !prepared.text.starts_with(&self.completed_prefix) {
            self.completed.clear();
            self.completed_diagnostics.clear();
            self.completed_prefix.clear();
        }
        let scan = boundary::scan(&prepared.text);
        let max_nesting_depth = self.limits.max_nesting_depth();
        for chunk in &scan.chunks {
            if chunk.end < prepared.text.len() && chunk.start >= self.completed_prefix.len() {
                match super::parse_chunk(
                    &prepared.text,
                    chunk.start,
                    chunk.end,
                    max_nesting_depth,
                    false,
                ) {
                    Ok(parsed) => {
                        self.completed.push(CachedStatement {
                            summary: parsed.summary,
                            ast: parsed.ast,
                        });
                    }
                    Err(super::ChunkParseError::NestingDepth { statement_id, span }) => {
                        let message =
                            super::nesting_limit_message(max_nesting_depth, "statement nesting");
                        self.completed_diagnostics.push(CachedDiagnostic {
                            statement_id,
                            span,
                            message,
                        });
                    }
                    Err(super::ChunkParseError::Syntax) => {}
                }
                self.completed_prefix = prepared.text[..chunk.end + 1].to_owned();
            }
        }
        let pending_start = self.completed_prefix.len();
        let mut pending = None;
        let mut has_implicit_close = false;
        let mut parsed_statement_count = self.completed.len();
        if pending_start < prepared.text.len() {
            has_implicit_close = boundary::implicit_close(&prepared.text[pending_start..]).needed;
            if let Ok(parsed) = super::parse_chunk(
                &prepared.text,
                pending_start,
                prepared.text.len(),
                max_nesting_depth,
                true,
            ) {
                parsed_statement_count += 1;
                let collides = has_implicit_close
                    && self
                        .completed
                        .iter()
                        .any(|cached| cached.summary.name == parsed.summary.name);
                if !collides {
                    pending = Some(CachedStatement {
                        summary: parsed.summary,
                        ast: parsed.ast,
                    });
                }
            }
        }
        let max_statements = self.limits.max_statements();
        if max_statements > 0 && parsed_statement_count > max_statements {
            let snapshot = StreamSnapshot {
                program: super::fatal_limit_snapshot(
                    format!("statement count exceeds limit of {max_statements}"),
                    scan.incomplete,
                    &self.state.values,
                ),
                is_incomplete: scan.incomplete,
                has_implicit_close,
            };
            self.latched = Some(snapshot.clone());
            return snapshot;
        }
        let mut statements = Vec::new();
        let mut asts: Vec<&syntax::StatementAst> = Vec::new();
        for cached in &self.completed {
            let mut summary = cached.summary.clone();
            summary.span = prepared.span(summary.span.start, summary.span.end);
            statements.push(summary);
            asts.push(&cached.ast);
        }
        if let Some(cached) = &pending {
            let mut summary = cached.summary.clone();
            summary.span = prepared.span(summary.span.start, summary.span.end);
            statements.push(summary);
            asts.push(&cached.ast);
        }
        let mut diagnostics = Vec::new();
        for cached in &self.completed_diagnostics {
            let mapped = prepared.span(cached.span.start, cached.span.end);
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticSource::Parser,
                    codes::LIMIT_EXCEEDED,
                    cached.message.clone(),
                )
                .with_statement_id(cached.statement_id.clone())
                .with_span(mapped),
            );
        }
        let pending_index = pending.as_ref().map(|_| asts.len().saturating_sub(1));
        let mut budget = eval::EvalBudget::new(&self.limits);
        let evaluation = eval::analyze_staged(
            &asts,
            &self.library,
            &self.functions,
            max_nesting_depth,
            &mut budget,
            eval::AnalysisStage::Streaming { pending_index },
            &self.state,
        );
        diagnostics.extend(evaluation.diagnostics);
        let program = ProgramSnapshot {
            statements,
            diagnostics,
            entry: evaluation.entry,
            unresolved: evaluation.unresolved,
            orphans: evaluation.orphans,
            incomplete: scan.incomplete,
            evaluated_tree: evaluation.tree,
            state_defaults: evaluation.state_defaults,
            runtime_program: std::sync::Arc::new(evaluation.runtime_program),
            eval_step_limit_exceeded: evaluation.eval_step_limit_exceeded,
        };
        StreamSnapshot {
            program,
            is_incomplete: scan.incomplete,
            has_implicit_close,
        }
    }
}
