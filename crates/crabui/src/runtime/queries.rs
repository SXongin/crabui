//! Query runtime state, tool-call lifecycle, and public query status views.

use std::collections::{BTreeMap, BTreeSet, HashMap};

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
    generation: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct QueryRuntimeState {
    definition: QueryStatement,
    tool_name: Option<String>,
    dependency_values: Object,
    latest: Option<Value>,
    errors: Vec<Diagnostic>,
    pending_request: Option<RequestId>,
    generation: u64,
}

impl QueryRuntimeState {
    fn fresh(definition: QueryStatement) -> Self {
        Self {
            definition,
            tool_name: None,
            dependency_values: Object::new(),
            latest: None,
            errors: Vec::new(),
            pending_request: None,
            generation: 0,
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
    /// The request belonged to a superseded generation and is discarded
    /// silently. The stale id is consumed by this resolution.
    Stale,
    /// The request id is unknown or already resolved.
    Unknown,
    /// A live query request resolved (success or structured failure).
    Resolved,
}

/// Maximum number of superseded request ids retained for silent discard.
///
/// Superseded generations keep their request ids only so a late tool result
/// can be recognized and discarded silently. A long-lived session that keeps
/// issuing fetches whose previous requests never resolve must not grow that
/// bookkeeping without bound, so the oldest superseded ids are evicted once
/// this window is full. An evicted, unknown, or already-resolved id takes the
/// same diagnostic no-op path.
const MAX_RETAINED_STALE_REQUESTS: usize = 64;

/// Ephemeral Query lifecycle state owned by one live session.
#[derive(Debug, Clone)]
pub(crate) struct QueryRuntime {
    states: Vec<QueryRuntimeState>,
    pending: BTreeMap<RequestId, PendingRequest>,
    /// Superseded request ids retained for silent discard, bounded to the
    /// most recently superseded [`MAX_RETAINED_STALE_REQUESTS`] entries.
    stale: BTreeSet<RequestId>,
}

impl QueryRuntime {
    pub(crate) fn new() -> Self {
        Self {
            states: Vec::new(),
            pending: BTreeMap::new(),
            stale: BTreeSet::new(),
        }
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
        next_request_id: &mut u64,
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
                self.retain_stale(request_id);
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
                    next_request_id,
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
        next_request_id: &mut u64,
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
                next_request_id,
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

    fn retain_stale(&mut self, request_id: RequestId) {
        self.stale.insert(request_id);
        while self.stale.len() > MAX_RETAINED_STALE_REQUESTS {
            self.stale.pop_first();
        }
    }

    /// Resolves a live query request, silently discarding a superseded
    /// generation once and classifying unknown, consumed, or evicted request
    /// ids. Only the most recent bounded window of superseded ids is retained
    /// (see [`MAX_RETAINED_STALE_REQUESTS`]); older ones resolve as unknown.
    pub(crate) fn resolve(&mut self, request_id: RequestId, outcome: ToolOutcome) -> Resolution {
        if self.stale.remove(&request_id) {
            return Resolution::Stale;
        }
        let Some(pending) = self.pending.remove(&request_id) else {
            return Resolution::Unknown;
        };
        let Some(index) = self
            .states
            .iter()
            .position(|state| state.definition.name() == pending.query)
        else {
            return Resolution::Stale;
        };
        if self.states[index].pending_request != Some(request_id)
            || self.states[index].generation != pending.generation
        {
            return Resolution::Stale;
        }
        self.states[index].pending_request = None;
        match outcome {
            ToolOutcome::Success(value) => {
                self.states[index].latest = Some(value);
                self.states[index].errors.clear();
                Resolution::Resolved
            }
            ToolOutcome::Error(error) => {
                let diagnostic = tool_error_diagnostic(&pending.query, &pending.tool, &error);
                self.states[index].errors = vec![diagnostic];
                Resolution::Resolved
            }
        }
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
        next_request_id: &mut u64,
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
        let args_eval = program.evaluate_query_arguments(
            definition,
            &seed,
            library,
            &config.custom_functions,
            &config.limits,
            budget,
        );
        let refresh_eval = program.evaluate_query_refresh(
            definition,
            &seed,
            library,
            &config.custom_functions,
            &config.limits,
            budget,
        );
        if tool_eval.limit_exceeded || args_eval.limit_exceeded || refresh_eval.limit_exceeded {
            let mut diagnostics = Vec::new();
            diagnostics.extend(tool_eval.diagnostics);
            diagnostics.extend(args_eval.diagnostics);
            diagnostics.extend(refresh_eval.diagnostics);
            return AttemptOutcome::LimitExceeded(query_limit_diagnostics(
                definition.name(),
                diagnostics,
            ));
        }
        persisted.merge_from_eval_state(&tool_eval.state);
        persisted.merge_from_eval_state(&args_eval.state);
        persisted.merge_from_eval_state(&refresh_eval.state);

        let tool_name = match tool_eval.value {
            Value::String(name) => Some(name),
            _ => None,
        };
        let arguments = match args_eval.value {
            Value::Object(object) => Some(object),
            _ => None,
        };
        let refresh_seconds = match refresh_eval.value {
            Value::Number(number) if number.as_f64() > 0.0 => Some(number.as_f64()),
            _ => None,
        };
        let dependency_values = dependency_snapshot(definition.dependencies(), persisted.state());

        if let Some(old_request) = self.states[index].pending_request.take() {
            self.pending.remove(&old_request);
            self.retain_stale(old_request);
        }
        self.states[index].generation = self.states[index].generation.saturating_add(1);
        self.states[index].tool_name = tool_name.clone();
        self.states[index].dependency_values = dependency_values;
        let generation = self.states[index].generation;

        let failure = if tool_name.is_none() {
            Some(
                Diagnostic::new(
                    DiagnosticSource::Query,
                    codes::RUNTIME_ERROR,
                    "query tool name must evaluate to a string",
                )
                .with_statement_id(definition.name()),
            )
        } else if let Some(tool) = tool_name.as_deref() {
            if !config.tools.contains(tool) {
                Some(tool_not_found_diagnostic(
                    definition.name(),
                    tool,
                    &config.tools,
                ))
            } else if arguments.is_none() {
                Some(
                    Diagnostic::new(
                        DiagnosticSource::Query,
                        codes::RUNTIME_ERROR,
                        "query arguments must evaluate to an object",
                    )
                    .with_statement_id(definition.name())
                    .with_tool_name(tool),
                )
            } else {
                None
            }
        } else {
            None
        };

        if let Some(diagnostic) = failure {
            self.states[index].errors = vec![diagnostic];
            self.states[index].pending_request = None;
            return AttemptOutcome::Effects(Vec::new());
        }

        let tool = tool_name.expect("validated above");
        let arguments = arguments.expect("validated above");
        let request_id = allocate_request_id(next_request_id);
        self.states[index].pending_request = Some(request_id);
        self.pending.insert(
            request_id,
            PendingRequest {
                query: definition.name().to_owned(),
                tool: tool.clone(),
                generation,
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
    let value = *next;
    *next = next.saturating_add(1);
    if *next == 0 {
        *next = 1;
    }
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
