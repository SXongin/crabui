//! Query runtime state, tool-call lifecycle, and public query status views.

use std::collections::{BTreeMap, HashMap};

use crate::diagnostics::{Diagnostic, DiagnosticSource, codes};
use crate::effects::{
    HostEffect, RefreshSchedule, RequestId, ToolError, ToolKind, ToolOutcome, ToolRequest,
};
use crate::library::ValidatedLibrary;
use crate::parser::{EvalBudget, QueryStatement, RuntimeProgram};
use crate::value::{Object, Value};

use super::config::RuntimeConfig;
use super::persisted::PersistedMessageState;

/// Read-only status view of one Query statement in a runtime snapshot.
///
/// A status exposes the query statement identity, last evaluated tool name,
/// whether a fetch is currently loading or refetching a previous result,
/// structured query errors, the resolved data visible to expressions
/// (latest successful result or defaults), the latest successful result when
/// present, the evaluated defaults, and the current request generation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct QueryStatus {
    name: String,
    tool: Option<String>,
    loading: bool,
    refetching: bool,
    errors: Vec<Diagnostic>,
    data: Value,
    latest: Option<Value>,
    defaults: Value,
    generation: u64,
}

impl QueryStatus {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        name: String,
        tool: Option<String>,
        loading: bool,
        refetching: bool,
        errors: Vec<Diagnostic>,
        data: Value,
        latest: Option<Value>,
        defaults: Value,
        generation: u64,
    ) -> Self {
        Self {
            name,
            tool,
            loading,
            refetching,
            errors,
            data,
            latest,
            defaults,
            generation,
        }
    }

    /// Query statement identifier.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Query statement identifier.
    ///
    /// Alias for [`QueryStatus::name`].
    pub fn statement_id(&self) -> &str {
        &self.name
    }

    /// Last evaluated tool name, when the query has a valid string tool name.
    pub fn tool(&self) -> Option<&str> {
        self.tool.as_deref()
    }

    /// Whether a fetch request for this query is currently in flight.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// Whether a fetch request for this query is currently in flight.
    ///
    /// Alias for [`QueryStatus::loading`].
    pub fn is_loading(&self) -> bool {
        self.loading
    }

    /// Whether a fetch is in flight while a previous result remains visible.
    pub fn refetching(&self) -> bool {
        self.refetching
    }

    /// Whether a fetch is in flight while a previous result remains visible.
    ///
    /// Alias for [`QueryStatus::refetching`].
    pub fn is_refetching(&self) -> bool {
        self.refetching
    }

    /// Structured query errors from the most recent fetch failure.
    pub fn errors(&self) -> &[Diagnostic] {
        &self.errors
    }

    /// Data currently visible to expressions: the latest successful result,
    /// or the evaluated defaults before the first success.
    pub fn data(&self) -> &Value {
        &self.data
    }

    /// Latest successful tool result, when one has arrived.
    pub fn latest_data(&self) -> Option<&Value> {
        self.latest.as_ref()
    }

    /// Latest successful tool result, when one has arrived.
    ///
    /// Alias for [`QueryStatus::latest_data`].
    pub fn latest(&self) -> Option<&Value> {
        self.latest.as_ref()
    }

    /// Evaluated default result shown before the first success and on
    /// failure before any success.
    pub fn default_data(&self) -> &Value {
        &self.defaults
    }

    /// Evaluated default result shown before the first success and on
    /// failure before any success.
    ///
    /// Alias for [`QueryStatus::default_data`].
    pub fn defaults(&self) -> &Value {
        &self.defaults
    }

    /// Current fetch generation for this query.
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

#[derive(Debug, Clone)]
struct PendingRequest {
    query: String,
    tool: String,
}

/// Bit reserved for query request ids; mutation request ids keep it clear so
/// the two kinds never collide.
const QUERY_REQUEST_KIND_BIT: u64 = 1 << 63;
/// Low bits of a query request id are a dense per-fetch sequence.
const QUERY_REQUEST_SEQUENCE_MASK: u64 = QUERY_REQUEST_KIND_BIT - 1;
/// Largest encodable query-fetch sequence.
const MAX_QUERY_SEQUENCE: u64 = QUERY_REQUEST_SEQUENCE_MASK;

fn encode_query_request_id(sequence: u64) -> RequestId {
    debug_assert!((1..=MAX_QUERY_SEQUENCE).contains(&sequence));
    RequestId::new(QUERY_REQUEST_KIND_BIT | (sequence & QUERY_REQUEST_SEQUENCE_MASK))
}

/// Decodes a query request id into its dense per-fetch sequence. Rejects ids
/// of another request kind, the zero sequence, and sequences above the
/// session's issued high-watermark.
fn decode_query_request_id(request_id: RequestId, last_issued_sequence: u64) -> Option<u64> {
    let raw = request_id.as_u64();
    if raw & QUERY_REQUEST_KIND_BIT == 0 {
        return None;
    }
    let sequence = raw & QUERY_REQUEST_SEQUENCE_MASK;
    if sequence == 0 || sequence > last_issued_sequence {
        return None;
    }
    Some(sequence)
}

#[derive(Debug, Clone)]
pub(crate) struct QueryRuntimeState {
    definition: QueryStatement,
    tool_name: Option<String>,
    dependency_values: Object,
    latest: Option<Value>,
    errors: Vec<Diagnostic>,
    evaluation_diagnostics: Vec<Diagnostic>,
    pending_request: Option<RequestId>,
    generation: u64,
    /// Sequence of the most recent live request resolved while the request id
    /// remains the live identity; cleared when a refetch supersedes it.
    last_resolved_sequence: u64,
}

impl QueryRuntimeState {
    fn fresh(definition: QueryStatement) -> Self {
        Self {
            definition,
            tool_name: None,
            dependency_values: Object::new(),
            latest: None,
            errors: Vec::new(),
            evaluation_diagnostics: Vec::new(),
            pending_request: None,
            generation: 0,
            last_resolved_sequence: 0,
        }
    }

    pub(crate) fn definition(&self) -> &QueryStatement {
        &self.definition
    }

    pub(crate) fn tool_name(&self) -> Option<&str> {
        self.tool_name.as_deref()
    }

    pub(crate) fn latest(&self) -> Option<&Value> {
        self.latest.as_ref()
    }

    pub(crate) fn errors(&self) -> &[Diagnostic] {
        &self.errors
    }

    pub(crate) fn evaluation_diagnostics(&self) -> &[Diagnostic] {
        &self.evaluation_diagnostics
    }

    pub(crate) fn is_loading(&self) -> bool {
        self.pending_request.is_some()
    }

    pub(crate) fn is_refetching(&self) -> bool {
        self.pending_request.is_some() && self.latest.is_some()
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
}

/// Effects and optional atomic limit-abort emitted by query synchronization.
#[derive(Debug, Clone)]
pub(crate) struct QuerySyncOutcome {
    pub(crate) effects: Vec<HostEffect>,
    pub(crate) limit_abort: Option<Vec<Diagnostic>>,
}

/// Result of forcing one named query to fetch.
#[derive(Debug, Clone)]
pub(crate) enum QueryFetchOutcome {
    /// Normal fetch attempt, with any effects to emit.
    Effects(Vec<HostEffect>),
    /// Evaluation-step overflow; the caller must abort the revision
    /// atomically.
    LimitExceeded(Vec<Diagnostic>),
}

/// Outcome of resolving one request id against the live query set.
#[derive(Debug, Clone)]
pub(crate) enum Resolution {
    /// The request was emitted by an earlier committed revision and is now
    /// superseded or removed; it is discarded silently forever.
    Stale,
    /// The request id is unknown, forged, or already resolved.
    Unknown,
    /// A live query request resolved (success or structured failure).
    Resolved,
}

/// Ephemeral Query lifecycle state owned by one live session.
///
/// Query request ids reserve the high bit and carry a dense per-fetch
/// sequence in the low bits. The runtime stores only live states, live pending
/// requests, and the single `last_issued_sequence` high-watermark, so memory
/// stays bounded by live queries no matter how many queries are removed,
/// edited, refetched, or aborted. The high-watermark tracks only sequences
/// whose effects were emitted by committed revisions; sequences allocated by
/// an aborted revision's discarded working runtime never become stale.
/// Classification needs no per-retired-id history: every emitted sequence is
/// in `1..=last_issued_sequence`; a pending sequence resolves its live
/// request, a live state's remembered `last_resolved_sequence` makes a
/// repeated resolve of the current already-resolved id unknown, and every
/// other emitted sequence is a silent stale discard forever. Never-emitted
/// sequences, including ids allocated by an aborted revision, are unknown
/// diagnostics.
#[derive(Debug, Clone)]
pub(crate) struct QueryRuntime {
    states: Vec<QueryRuntimeState>,
    pending: BTreeMap<RequestId, PendingRequest>,
    /// Highest dense query-fetch sequence whose effects were emitted by a
    /// committed revision in this session, including requests retired by
    /// source edits or supersession. Aborted revisions never advance it.
    last_issued_sequence: u64,
}

impl QueryRuntime {
    pub(crate) fn new() -> Self {
        Self {
            states: Vec::new(),
            pending: BTreeMap::new(),
            last_issued_sequence: 0,
        }
    }

    /// Resets live query states after an abort while keeping the committed
    /// sequence high-watermark so previously emitted request ids stay stale
    /// forever. Sequences the aborted working runtime allocated are dropped.
    pub(crate) fn reset_preserving_sequences(&self) -> Self {
        Self {
            states: Vec::new(),
            pending: BTreeMap::new(),
            last_issued_sequence: self.last_issued_sequence,
        }
    }

    fn allocate_sequence(&mut self) -> u64 {
        let sequence = self
            .last_issued_sequence
            .saturating_add(1)
            .clamp(1, MAX_QUERY_SEQUENCE);
        self.last_issued_sequence = self.last_issued_sequence.max(sequence);
        sequence
    }

    pub(crate) fn states(&self) -> &[QueryRuntimeState] {
        &self.states
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.states
            .iter()
            .any(|state| state.definition.name() == name)
    }

    pub(crate) fn latest_results(&self) -> BTreeMap<String, Value> {
        let mut results = BTreeMap::new();
        for state in &self.states {
            if let Some(latest) = &state.latest {
                results.insert(state.definition.name().to_owned(), latest.clone());
            }
        }
        results
    }

    /// Reconciles query states with the effective program definitions and
    /// returns any tool-call/refresh effects for initial, changed, new, or
    /// literal-dependency-triggered fetches.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn synchronize(
        &mut self,
        definitions: &[QueryStatement],
        program: &RuntimeProgram,
        library: &ValidatedLibrary,
        config: &RuntimeConfig,
        persisted: &mut PersistedMessageState,
        mutation_results: &BTreeMap<String, Value>,
        budget: &mut EvalBudget,
    ) -> QuerySyncOutcome {
        let mut old_by_name: HashMap<String, QueryRuntimeState> = self
            .states
            .drain(..)
            .map(|state| (state.definition.name().to_owned(), state))
            .collect();
        let mut states = Vec::with_capacity(definitions.len());
        let mut changed_flags = Vec::with_capacity(definitions.len());
        for definition in definitions {
            if let Some(mut state) = old_by_name.remove(definition.name()) {
                let changed = !state.definition.same_definition(definition);
                state.definition = definition.clone();
                states.push(state);
                changed_flags.push(changed);
            } else {
                states.push(QueryRuntimeState::fresh(definition.clone()));
                changed_flags.push(true);
            }
        }
        for (_, disposed) in old_by_name {
            if let Some(request_id) = disposed.pending_request {
                self.pending.remove(&request_id);
            }
        }
        self.states = states;

        let mut effects = Vec::new();
        for (index, changed) in changed_flags.into_iter().enumerate() {
            let definition = self.states[index].definition.clone();
            let mut should_fetch = changed;
            if !should_fetch {
                let current = dependency_snapshot(definition.dependencies(), persisted.state());
                if current != self.states[index].dependency_values {
                    should_fetch = true;
                }
            }
            if should_fetch {
                match self.issue_attempt(
                    index,
                    &definition,
                    program,
                    library,
                    config,
                    persisted,
                    mutation_results,
                    budget,
                ) {
                    AttemptOutcome::Effects(mut attempt_effects) => {
                        effects.append(&mut attempt_effects);
                    }
                    AttemptOutcome::LimitExceeded(diagnostics) => {
                        return QuerySyncOutcome {
                            effects: Vec::new(),
                            limit_abort: Some(diagnostics),
                        };
                    }
                }
            }
        }
        QuerySyncOutcome {
            effects,
            limit_abort: None,
        }
    }

    /// Forces one named query to fetch, returning `None` when the name is not
    /// a current query statement.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn force_fetch(
        &mut self,
        name: &str,
        program: &RuntimeProgram,
        library: &ValidatedLibrary,
        config: &RuntimeConfig,
        persisted: &mut PersistedMessageState,
        mutation_results: &BTreeMap<String, Value>,
        budget: &mut EvalBudget,
    ) -> Option<QueryFetchOutcome> {
        let index = self
            .states
            .iter()
            .position(|state| state.definition.name() == name)?;
        let definition = self.states[index].definition.clone();
        Some(
            match self.issue_attempt(
                index,
                &definition,
                program,
                library,
                config,
                persisted,
                mutation_results,
                budget,
            ) {
                AttemptOutcome::Effects(effects) => QueryFetchOutcome::Effects(effects),
                AttemptOutcome::LimitExceeded(diagnostics) => {
                    QueryFetchOutcome::LimitExceeded(diagnostics)
                }
            },
        )
    }

    /// Resolves a live query request, silently discarding any superseded or
    /// removed emitted request forever and classifying unknown, forged,
    /// aborted, or already-resolved ids as unknown.
    pub(crate) fn resolve(&mut self, request_id: RequestId, outcome: ToolOutcome) -> Resolution {
        let Some(sequence) = decode_query_request_id(request_id, self.last_issued_sequence) else {
            return Resolution::Unknown;
        };
        if let Some(pending) = self.pending.remove(&request_id) {
            let Some(index) = self
                .states
                .iter()
                .position(|state| state.definition.name() == pending.query)
            else {
                return Resolution::Unknown;
            };
            if self.states[index].pending_request != Some(request_id) {
                return Resolution::Unknown;
            }
            let state = &mut self.states[index];
            state.pending_request = None;
            state.last_resolved_sequence = sequence;
            return match outcome {
                ToolOutcome::Success(value) => {
                    state.latest = Some(value);
                    state.errors.clear();
                    Resolution::Resolved
                }
                ToolOutcome::Error(error) => {
                    let diagnostic = tool_error_diagnostic(&pending.query, &pending.tool, &error);
                    state.errors = vec![diagnostic];
                    Resolution::Resolved
                }
            };
        }
        if self
            .states
            .iter()
            .any(|state| state.last_resolved_sequence == sequence)
        {
            return Resolution::Unknown;
        }
        Resolution::Stale
    }

    fn begin_attempt(
        &mut self,
        index: usize,
        definition: &QueryStatement,
        persisted: &PersistedMessageState,
        tool_name: Option<String>,
        evaluation_diagnostics: Vec<Diagnostic>,
    ) {
        let dependency_values = dependency_snapshot(definition.dependencies(), persisted.state());
        if let Some(old_request) = self.states[index].pending_request.take() {
            self.pending.remove(&old_request);
        }
        self.states[index].last_resolved_sequence = 0;
        self.states[index].generation = self.states[index].generation.saturating_add(1);
        self.states[index].tool_name = tool_name;
        self.states[index].dependency_values = dependency_values;
        self.states[index].evaluation_diagnostics = evaluation_diagnostics;
    }

    #[allow(clippy::too_many_arguments)]
    fn fail_attempt(
        &mut self,
        index: usize,
        definition: &QueryStatement,
        persisted: &PersistedMessageState,
        tool_name: Option<String>,
        diagnostic: Diagnostic,
        evaluation_diagnostics: Vec<Diagnostic>,
    ) -> AttemptOutcome {
        self.begin_attempt(
            index,
            definition,
            persisted,
            tool_name,
            evaluation_diagnostics,
        );
        self.states[index].errors = vec![diagnostic];
        self.states[index].pending_request = None;
        AttemptOutcome::Effects(Vec::new())
    }

    #[allow(clippy::too_many_arguments)]
    fn issue_attempt(
        &mut self,
        index: usize,
        definition: &QueryStatement,
        program: &RuntimeProgram,
        library: &ValidatedLibrary,
        config: &RuntimeConfig,
        persisted: &mut PersistedMessageState,
        mutation_results: &BTreeMap<String, Value>,
        budget: &mut EvalBudget,
    ) -> AttemptOutcome {
        let mut seed = persisted.eval_state();
        seed.query_results = self.latest_results();
        seed.mutation_results = mutation_results.clone();
        let tool_eval = program.evaluate_query_tool(
            definition,
            &seed,
            library,
            &config.custom_functions,
            &config.limits,
            budget,
        );
        if tool_eval.limit_exceeded {
            return AttemptOutcome::LimitExceeded(query_limit_diagnostics(
                definition.name(),
                tool_eval.diagnostics,
            ));
        }
        let mut evaluation_diagnostics = Vec::new();
        extend_unique_diagnostics(&mut evaluation_diagnostics, &tool_eval.diagnostics);
        let tool_name = match &tool_eval.value {
            Value::String(name) => Some(name.clone()),
            _ => None,
        };
        let tool_failure = if tool_name.is_none() {
            Some(
                Diagnostic::new(
                    DiagnosticSource::Query,
                    codes::RUNTIME_ERROR,
                    "query tool name must evaluate to a string",
                )
                .with_statement_id(definition.name()),
            )
        } else if let Some(tool) = tool_name.as_deref() {
            if config.tools.contains(tool) {
                None
            } else {
                Some(tool_not_found_diagnostic(
                    definition.name(),
                    tool,
                    &config.tools,
                ))
            }
        } else {
            None
        };
        if let Some(diagnostic) = tool_failure {
            persisted.merge_from_eval_state(&tool_eval.state);
            return self.fail_attempt(
                index,
                definition,
                persisted,
                tool_name,
                diagnostic,
                evaluation_diagnostics,
            );
        }

        let args_eval = program.evaluate_query_arguments(
            definition,
            &seed,
            library,
            &config.custom_functions,
            &config.limits,
            budget,
        );
        if args_eval.limit_exceeded {
            let mut diagnostics = tool_eval.diagnostics;
            diagnostics.extend(args_eval.diagnostics);
            return AttemptOutcome::LimitExceeded(query_limit_diagnostics(
                definition.name(),
                diagnostics,
            ));
        }
        extend_unique_diagnostics(&mut evaluation_diagnostics, &args_eval.diagnostics);
        let arguments = match args_eval.value {
            Value::Object(object) => Some(object),
            _ => None,
        };
        if arguments.is_none() {
            let tool = tool_name.clone().expect("validated above");
            let diagnostic = Diagnostic::new(
                DiagnosticSource::Query,
                codes::RUNTIME_ERROR,
                "query arguments must evaluate to an object",
            )
            .with_statement_id(definition.name())
            .with_tool_name(tool);
            persisted.merge_from_eval_state(&tool_eval.state);
            persisted.merge_from_eval_state(&args_eval.state);
            return self.fail_attempt(
                index,
                definition,
                persisted,
                tool_name,
                diagnostic,
                evaluation_diagnostics,
            );
        }

        let refresh_eval = program.evaluate_query_refresh(
            definition,
            &seed,
            library,
            &config.custom_functions,
            &config.limits,
            budget,
        );
        if refresh_eval.limit_exceeded {
            let mut diagnostics = tool_eval.diagnostics;
            diagnostics.extend(args_eval.diagnostics);
            diagnostics.extend(refresh_eval.diagnostics);
            return AttemptOutcome::LimitExceeded(query_limit_diagnostics(
                definition.name(),
                diagnostics,
            ));
        }
        extend_unique_diagnostics(&mut evaluation_diagnostics, &refresh_eval.diagnostics);
        persisted.merge_from_eval_state(&tool_eval.state);
        persisted.merge_from_eval_state(&args_eval.state);
        persisted.merge_from_eval_state(&refresh_eval.state);

        let arguments = arguments.expect("validated above");
        let refresh_seconds = match refresh_eval.value {
            Value::Number(number) if number.as_f64() > 0.0 => Some(number.as_f64()),
            _ => None,
        };
        let tool = tool_name.clone().expect("validated above");
        self.begin_attempt(
            index,
            definition,
            persisted,
            tool_name,
            evaluation_diagnostics,
        );
        let generation = self.states[index].generation;
        let sequence = self.allocate_sequence();
        let request_id = encode_query_request_id(sequence);
        self.states[index].pending_request = Some(request_id);
        self.pending.insert(
            request_id,
            PendingRequest {
                query: definition.name().to_owned(),
                tool: tool.clone(),
            },
        );
        let mut effects = Vec::with_capacity(2);
        effects.push(HostEffect::ToolCall(ToolRequest {
            request_id,
            tool,
            arguments,
            kind: ToolKind::Query,
        }));
        if let Some(seconds) = refresh_seconds {
            effects.push(HostEffect::Refresh(RefreshSchedule::new(
                definition.name(),
                generation,
                seconds,
            )));
        }
        AttemptOutcome::Effects(effects)
    }
}

enum AttemptOutcome {
    Effects(Vec<HostEffect>),
    LimitExceeded(Vec<Diagnostic>),
}

pub(crate) fn extend_unique_diagnostics(target: &mut Vec<Diagnostic>, diagnostics: &[Diagnostic]) {
    for diagnostic in diagnostics {
        if !target.contains(diagnostic) {
            target.push(diagnostic.clone());
        }
    }
}

pub(crate) fn query_limit_diagnostics(
    query: &str,
    mut diagnostics: Vec<Diagnostic>,
) -> Vec<Diagnostic> {
    let mut deduplicated = Vec::with_capacity(diagnostics.len() + 1);
    for diagnostic in diagnostics.drain(..) {
        if !deduplicated.contains(&diagnostic) {
            deduplicated.push(diagnostic);
        }
    }
    if !deduplicated
        .iter()
        .any(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
    {
        deduplicated.push(
            Diagnostic::new(
                DiagnosticSource::Query,
                codes::LIMIT_EXCEEDED,
                format!("query \"{query}\" evaluation exceeds the step limit"),
            )
            .with_statement_id(query),
        );
    }
    deduplicated
}

fn dependency_snapshot(dependencies: &[String], values: &Object) -> Object {
    let mut snapshot = Object::with_capacity(dependencies.len());
    for dependency in dependencies {
        snapshot.insert(
            dependency.clone(),
            values.get(dependency).cloned().unwrap_or(Value::Null),
        );
    }
    snapshot
}

fn tool_not_found_diagnostic(
    query: &str,
    tool: &str,
    catalog: &crate::effects::ToolCatalog,
) -> Diagnostic {
    let names = catalog.iter().collect::<Vec<_>>().join(", ");
    Diagnostic::new(
        DiagnosticSource::Query,
        codes::TOOL_NOT_FOUND,
        format!("Unknown tool \"{tool}\""),
    )
    .with_statement_id(query)
    .with_tool_name(tool)
    .with_hint(format!("Available tools: {names}"))
}

pub(crate) fn allocate_request_id(next: &mut u64) -> RequestId {
    const MAX_MUTATION_REQUEST_ID: u64 = QUERY_REQUEST_KIND_BIT - 1;
    let mut value = *next & MAX_MUTATION_REQUEST_ID;
    if value == 0 {
        value = 1;
    }
    *next = if value >= MAX_MUTATION_REQUEST_ID {
        1
    } else {
        value + 1
    };
    RequestId::new(value)
}

fn tool_error_diagnostic(query: &str, tool: &str, error: &ToolError) -> Diagnostic {
    let code = if error.code.as_deref() == Some(codes::MCP_ERROR) {
        codes::MCP_ERROR
    } else {
        codes::TOOL_ERROR
    };
    Diagnostic::new(DiagnosticSource::Query, code, error.message.clone())
        .with_statement_id(query)
        .with_tool_name(tool)
}
