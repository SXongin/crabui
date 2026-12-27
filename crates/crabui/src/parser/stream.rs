//! Stateful streaming parser over the shared statement-boundary scanner.

use crate::diagnostics::{Diagnostic, DiagnosticSource, Span, codes};
use crate::library::ValidatedLibrary;
use crate::limits::Limits;

use super::boundary;
use super::{ProgramSnapshot, StatementSummary, eval, source, syntax};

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
    source: String,
    completed: Vec<CachedStatement>,
    completed_diagnostics: Vec<CachedDiagnostic>,
    completed_prefix: String,
    latched: Option<StreamSnapshot>,
}

impl StreamParser {
    /// Creates a streaming parser with default limits.
    pub fn new(library: &ValidatedLibrary) -> Self {
        Self::with_limits(library, &Limits::default())
    }

    /// Creates a streaming parser with explicit limits.
    pub fn with_limits(library: &ValidatedLibrary, limits: &Limits) -> Self {
        Self {
            library: library.clone(),
            limits: limits.clone(),
            source: String::new(),
            completed: Vec::new(),
            completed_diagnostics: Vec::new(),
            completed_prefix: String::new(),
            latched: None,
        }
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
        if let Some(snapshot) = self.latched {
            return snapshot.program;
        }
        super::parse_with(&self.source, &self.library, &self.limits)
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
                        let effective = super::effective_depth_limit(max_nesting_depth);
                        let message = if max_nesting_depth == 0 {
                            format!("statement nesting exceeds stack-safety ceiling of {effective}")
                        } else {
                            format!("statement nesting exceeds limit of {effective}")
                        };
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
        let evaluation = eval::analyze_staged(
            &asts,
            &self.library,
            &super::CustomFunctions::new(),
            max_nesting_depth,
            self.limits.max_eval_steps(),
            eval::AnalysisStage::Streaming { pending_index },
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
        };
        StreamSnapshot {
            program,
            is_incomplete: scan.incomplete,
            has_implicit_close,
        }
    }
}
