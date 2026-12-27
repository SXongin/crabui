//! Span-preserving incremental statement merging (`language.md` §7).

use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{self, AssertUnwindSafe};

use crate::diagnostics::{Diagnostic, DiagnosticSource, Span, codes};
use crate::library::ValidatedLibrary;
use crate::limits::Limits;

use super::evaluated::EvaluatedTree;
use super::source::{self, PreparedSource};
use super::syntax::{Expr, Literal, StatementAst};
use super::{CustomFunctions, EvalState, ProgramSnapshot, StatementKind, boundary, eval};

/// The result of merging an edit-mode patch into a stored program.
///
/// Fields stay private and the type is non-exhaustive so later metadata
/// accessors can be added without breaking callers.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeResult {
    merged_source: String,
    program: ProgramSnapshot,
    fatal: bool,
}

impl MergeResult {
    /// The merged program source text.
    ///
    /// Empty when [`MergeResult::is_fatal`] is true; [`MergeResult::diagnostics`]
    /// then carries the failure. It is also legitimately empty when an edit
    /// deletes every statement.
    pub fn merged_source(&self) -> &str {
        &self.merged_source
    }

    /// Whether the merge failed due to a fatal input limit or contained parser
    /// failure, leaving [`MergeResult::merged_source`] empty and no program
    /// statements. Callers keep their previously stored source on a fatal
    /// result.
    pub fn is_fatal(&self) -> bool {
        self.fatal
    }

    /// Diagnostics from re-parsing and analyzing the merged source.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.program.diagnostics()
    }

    /// Statement metadata from re-parsing the merged source.
    pub fn statements(&self) -> &[super::StatementSummary] {
        self.program.statements()
    }

    /// The full re-parsed and analyzed program snapshot.
    pub fn program(&self) -> &ProgramSnapshot {
        &self.program
    }
}

struct EditStatement {
    ast: StatementAst,
    text: String,
    raw_span: Span,
}

impl EditStatement {
    fn name(&self) -> &str {
        &self.ast.name
    }
}

struct Edit {
    start: usize,
    end: usize,
    replacement: String,
}

enum MergedOrigin {
    Current {
        raw_span: Span,
        replacement: Option<String>,
    },
    Added(String),
}

struct MergedStatement {
    name: String,
    ast: StatementAst,
    origin: MergedOrigin,
}

/// Merges an edit-mode patch into a stored program by statement name.
///
/// Both texts are prepared per `language.md` §1.2 and split with the shared
/// statement-boundary scanner. Matching names are replaced in place, new names
/// are appended in patch order, top-level literal `name = null` statements in
/// the patch delete the statement, and unreachable value statements are removed
/// only when a `root` statement exists. The merged source is re-parsed through
/// the normal analyzer.
///
/// Default safety limits apply to both raw inputs before preparation: a raw
/// current or patch text exceeding the source-byte limit, or yielding more
/// statements than the statement-count limit, returns a fatal `limit-exceeded`
/// diagnostic with empty merged source and no program statements instead of
/// parsing or merging the oversized input.
pub fn merge_statements(current: &str, patch: &str, library: &ValidatedLibrary) -> MergeResult {
    let limits = Limits::default();
    let mut budget = eval::EvalBudget::new(&limits);
    merge_statements_with_options(
        current,
        patch,
        library,
        &limits,
        &CustomFunctions::new(),
        &EvalState::default(),
        &mut budget,
    )
}

pub(crate) fn merge_statements_with_options(
    current: &str,
    patch: &str,
    library: &ValidatedLibrary,
    limits: &Limits,
    functions: &CustomFunctions,
    state: &EvalState,
    budget: &mut eval::EvalBudget,
) -> MergeResult {
    match panic::catch_unwind(AssertUnwindSafe(|| {
        merge_inner(current, patch, library, limits, functions, state, budget)
    })) {
        Ok(result) => result,
        Err(_) => MergeResult {
            merged_source: String::new(),
            fatal: true,
            program: ProgramSnapshot {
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
                state_defaults: state.values.clone(),
                runtime_program: std::sync::Arc::new(super::RuntimeProgram::default()),
                eval_step_limit_exceeded: false,
            },
        },
    }
}

fn merge_inner(
    current: &str,
    patch: &str,
    library: &ValidatedLibrary,
    limits: &Limits,
    functions: &CustomFunctions,
    state: &EvalState,
    budget: &mut eval::EvalBudget,
) -> MergeResult {
    let max_source_bytes = limits.max_source_bytes();
    if max_source_bytes > 0 && current.len() > max_source_bytes {
        return fatal_limit_result(
            format!("source exceeds limit of {max_source_bytes} bytes"),
            false,
            state,
        );
    }
    if max_source_bytes > 0 && patch.len() > max_source_bytes {
        return fatal_limit_result(
            format!("source exceeds limit of {max_source_bytes} bytes"),
            false,
            state,
        );
    }
    let max_nesting_depth = limits.max_nesting_depth();
    let max_statements = limits.max_statements();
    let prepared_current = source::prepare(current);
    let current_statements =
        match collect_statements(&prepared_current, max_nesting_depth, max_statements) {
            Ok(statements) => statements,
            Err(limit) => {
                return fatal_limit_result(limit.message, limit.incomplete, state);
            }
        };
    let prepared_patch = source::prepare(patch);
    let patch_statements =
        match collect_statements(&prepared_patch, max_nesting_depth, max_statements) {
            Ok(statements) => statements,
            Err(limit) => {
                return fatal_limit_result(limit.message, limit.incomplete, state);
            }
        };

    let current_last = last_indices(&current_statements);
    let patch_last = last_indices(&patch_statements);

    let mut edits: Vec<Edit> = Vec::new();
    let mut merged: Vec<MergedStatement> = Vec::new();

    // Earlier duplicates are dropped so the merged program has each name once.
    for (index, statement) in current_statements.iter().enumerate() {
        if current_last.get(statement.name()) != Some(&index) {
            edits.push(deletion_edit(current, statement.raw_span));
        }
    }

    for (index, statement) in current_statements.iter().enumerate() {
        if current_last.get(statement.name()) != Some(&index) {
            continue;
        }
        if let Some(&patch_index) = patch_last.get(statement.name()) {
            let patch_statement = &patch_statements[patch_index];
            if is_null_literal(&patch_statement.ast.expr) {
                edits.push(deletion_edit(current, statement.raw_span));
            } else {
                merged.push(MergedStatement {
                    name: statement.name().to_owned(),
                    ast: patch_statement.ast.clone(),
                    origin: MergedOrigin::Current {
                        raw_span: statement.raw_span,
                        replacement: Some(patch_statement.text.clone()),
                    },
                });
            }
        } else {
            merged.push(MergedStatement {
                name: statement.name().to_owned(),
                ast: statement.ast.clone(),
                origin: MergedOrigin::Current {
                    raw_span: statement.raw_span,
                    replacement: None,
                },
            });
        }
    }

    for (index, statement) in patch_statements.iter().enumerate() {
        if patch_last.get(statement.name()) != Some(&index) {
            continue;
        }
        if is_null_literal(&statement.ast.expr) {
            continue;
        }
        if !current_last.contains_key(statement.name()) {
            merged.push(MergedStatement {
                name: statement.name().to_owned(),
                ast: statement.ast.clone(),
                origin: MergedOrigin::Added(statement.text.clone()),
            });
        }
    }

    let garbage_collected = garbage_collected_names(&merged);

    let mut appended: Vec<String> = Vec::new();
    for statement in merged {
        let removed = garbage_collected.contains(&statement.name);
        match statement.origin {
            MergedOrigin::Current {
                raw_span,
                replacement,
            } => {
                if removed {
                    edits.push(deletion_edit(current, raw_span));
                } else if let Some(text) = replacement {
                    edits.push(Edit {
                        start: raw_span.start().min(current.len()),
                        end: raw_span.end().min(current.len()),
                        replacement: text,
                    });
                }
            }
            MergedOrigin::Added(text) => {
                if !removed {
                    appended.push(text);
                }
            }
        }
    }

    if !appended.is_empty() {
        let offset = append_offset(current, &prepared_current);
        let mut insertion = String::new();
        if offset > 0 && !current.as_bytes()[..offset].ends_with(b"\n") {
            insertion.push('\n');
        }
        insertion.push_str(&appended.join("\n"));
        if offset < current.len() || current.ends_with('\n') {
            insertion.push('\n');
        }
        edits.push(Edit {
            start: offset,
            end: offset,
            replacement: insertion,
        });
    }

    let merged_source = apply_edits(current, edits);
    let program = super::parse_with_state_and_limits_and_budget(
        &merged_source,
        library,
        functions,
        limits,
        state,
        budget,
    );
    MergeResult {
        merged_source,
        program,
        fatal: false,
    }
}

fn garbage_collected_names(merged: &[MergedStatement]) -> HashSet<String> {
    if !merged.iter().any(|statement| statement.name == "root") {
        return HashSet::new();
    }
    let names: HashSet<&str> = merged
        .iter()
        .map(|statement| statement.name.as_str())
        .collect();
    let mut reachable: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    reachable.insert("root".to_owned());
    queue.push_back("root".to_owned());

    let enqueue_references =
        |expr: &Expr, reachable: &mut HashSet<String>, queue: &mut VecDeque<String>| {
            let mut references = Vec::new();
            eval::collect_expr_references(expr, &mut references);
            for reference in references {
                if reference.starts_with('$') || !names.contains(reference.as_str()) {
                    continue;
                }
                if reachable.insert(reference.clone()) {
                    queue.push_back(reference);
                }
            }
        };

    for statement in merged {
        if matches!(
            statement.ast.kind,
            StatementKind::Query | StatementKind::Mutation | StatementKind::State
        ) {
            enqueue_references(&statement.ast.expr, &mut reachable, &mut queue);
        }
    }
    while let Some(name) = queue.pop_front() {
        let Some(statement) = merged.iter().find(|statement| statement.name == name) else {
            continue;
        };
        enqueue_references(&statement.ast.expr, &mut reachable, &mut queue);
    }
    merged
        .iter()
        .filter(|statement| {
            statement.ast.kind == StatementKind::Value && !reachable.contains(&statement.name)
        })
        .map(|statement| statement.name.clone())
        .collect()
}

fn last_indices(statements: &[EditStatement]) -> HashMap<&str, usize> {
    let mut last = HashMap::new();
    for (index, statement) in statements.iter().enumerate() {
        last.insert(statement.name(), index);
    }
    last
}

struct MergeLimit {
    message: String,
    incomplete: bool,
}

fn fatal_limit_result(message: String, incomplete: bool, state: &EvalState) -> MergeResult {
    MergeResult {
        merged_source: String::new(),
        program: super::fatal_limit_snapshot(message, incomplete, &state.values),
        fatal: true,
    }
}

fn collect_statements(
    prepared: &PreparedSource,
    max_nesting_depth: usize,
    max_statements: usize,
) -> Result<Vec<EditStatement>, MergeLimit> {
    let scan = boundary::scan(&prepared.text);
    let incomplete = scan.incomplete;
    let chunk_count = scan.chunks.len();
    let mut statements = Vec::new();
    for (index, chunk) in scan.chunks.into_iter().enumerate() {
        let allow_implicit_close = index + 1 == chunk_count && chunk.end == prepared.text.len();
        let Ok(parsed) = super::parse_chunk(
            &prepared.text,
            chunk.start,
            chunk.end,
            max_nesting_depth,
            allow_implicit_close,
        ) else {
            continue;
        };
        if max_statements > 0 && statements.len() >= max_statements {
            return Err(MergeLimit {
                message: format!("statement count exceeds limit of {max_statements}"),
                incomplete,
            });
        }
        let span = parsed.summary.span;
        let raw_span = prepared.span(span.start, span.end);
        let text = prepared.text[span.start..span.end].to_owned();
        statements.push(EditStatement {
            ast: parsed.ast,
            text,
            raw_span,
        });
    }
    Ok(statements)
}

fn is_null_literal(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(Literal::Null) => true,
        Expr::Group(inner) => is_null_literal(inner),
        _ => false,
    }
}

fn deletion_edit(raw: &str, span: Span) -> Edit {
    let start = span.start().min(raw.len());
    let end = span.end().min(raw.len());
    let line_start = raw[..start].rfind('\n').map_or(0, |index| index + 1);
    if raw[line_start..start].trim().is_empty() {
        let line_end = raw[end..]
            .find('\n')
            .map_or(raw.len(), |index| end + index + 1);
        Edit {
            start: line_start,
            end: line_end,
            replacement: String::new(),
        }
    } else {
        Edit {
            start,
            end,
            replacement: String::new(),
        }
    }
}

fn append_offset(raw: &str, prepared: &PreparedSource) -> usize {
    if prepared.text.is_empty() {
        if let Some(offset) = last_closing_fence_start(raw) {
            return offset;
        }
        return raw.len();
    }
    let raw_end = prepared
        .map
        .get(prepared.text.len())
        .copied()
        .unwrap_or(raw.len())
        .min(raw.len());
    if let Some(index) = raw[raw_end..].find('\n') {
        raw_end + index + 1
    } else {
        raw.len()
    }
}

fn last_closing_fence_start(raw: &str) -> Option<usize> {
    let mut fence_starts = Vec::new();
    let mut line_start = 0usize;
    for line in raw.split_inclusive('\n') {
        let content_end = line.len().saturating_sub(1);
        let content = if line.ends_with('\n') {
            line[..content_end]
                .strip_suffix('\r')
                .unwrap_or(&line[..content_end])
        } else {
            line.strip_suffix('\r').unwrap_or(line)
        };
        if content.starts_with("```") {
            fence_starts.push(line_start);
        }
        line_start += line.len();
    }
    if fence_starts.len() >= 2 && fence_starts.len() % 2 == 0 {
        fence_starts.last().copied()
    } else {
        None
    }
}

fn apply_edits(raw: &str, mut edits: Vec<Edit>) -> String {
    edits.sort_by_key(|edit| (edit.start, edit.end));
    let mut output = String::with_capacity(raw.len());
    let mut cursor = 0usize;
    for edit in edits {
        let start = edit.start.min(raw.len());
        let end = edit.end.min(raw.len());
        if start < cursor || end < start {
            continue;
        }
        output.push_str(&raw[cursor..start]);
        output.push_str(&edit.replacement);
        cursor = end;
    }
    output.push_str(&raw[cursor..]);
    output
}
