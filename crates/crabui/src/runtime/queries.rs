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
/// Low bits of a query request id encode the request generation within one
/// query-state serial.
const QUERY_REQUEST_GENERATION_BITS: u32 = 32;
const QUERY_REQUEST_GENERATION_MASK: u64 = (1 << QUERY_REQUEST_GENERATION_BITS) - 1;
/// Largest generation encodable for a query serial before that state rotates
/// to a fresh serial, keeping old generations stale instead of ambiguous.
const MAX_ENCODED_GENERATION: u64 = QUERY_REQUEST_GENERATION_MASK;
/// Largest query-state serial encodable above the generation bits and below
/// the query kind bit.
const MAX_QUERY_SERIAL: u64 = (1 << (63 - QUERY_REQUEST_GENERATION_BITS)) - 1;

#[derive(Debug, Clone, Copy)]
struct DecodedQueryRequest {
    serial: u64,
    generation: u64,
}

fn encode_query_request_id(serial: u64, generation: u64) -> RequestId {
    debug_assert!((1..=MAX_QUERY_SERIAL).contains(&serial));
    debug_assert!((1..=MAX_ENCODED_GENERATION).contains(&generation));
    RequestId::new(
        QUERY_REQUEST_KIND_BIT
            | (serial << QUERY_REQUEST_GENERATION_BITS)
            | (generation & QUERY_REQUEST_GENERATION_MASK),
    )
}

fn decode_query_request_id(request_id: RequestId) -> Option<DecodedQueryRequest> {
    let raw = request_id.as_u64();
    if raw & QUERY_REQUEST_KIND_BIT == 0 {
        return None;
    }
    let serial = (raw >> QUERY_REQUEST_GENERATION_BITS) & MAX_QUERY_SERIAL;
    let generation = raw & QUERY_REQUEST_GENERATION_MASK;
    if serial == 0 || generation == 0 {
        return None;
    }
    Some(DecodedQueryRequest { serial, generation })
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
    serial: u64,
    request_generation: u64,
}

impl QueryRuntimeState {
    fn fresh(definition: QueryStatement, serial: u64) -> Self {
        Self {
            definition,
            tool_name: None,
            dependency_values: Object::new(),
            latest: None,
            errors: Vec::new(),
            pending_request: None,
            generation: 0,
            serial,
            request_generation: 0,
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
    /// The request belonged to a superseded generation or retired query state
    /// and is discarded silently forever.
    Stale,
    /// The request id is unknown, forged, or already resolved.
    Unknown,
    /// A live query request resolved (success or structured failure).
    Resolved,
}

/// Ephemeral Query lifecycle state owned by one live session.
///
/// Superseded query requests are classified from the id itself: a query id
/// encodes its owning state serial and request generation, while bookkeeping
/// holds the live states, the highest allocated serial, and each retired
/// serial's highest issued generation. That makes stale discard bounded by
/// live plus retired query-state history without ever evicting an issued
/// request id into the unknown diagnostic path or accepting a forged future
/// generation as stale.
#[derive(Debug, Clone)]
pub(crate) struct QueryRuntime {
    states: Vec<QueryRuntimeState>,
    pending: BTreeMap<RequestId, PendingRequest>,
    /// Highest query-state serial ever allocated in this session, including
    /// states retired by source edits or aborts.
    last_serial: u64,
    /// Highest issued request generation for each retired query-state serial,
    /// bounded by retired query states rather than by request or refresh count.
    retired_generations: BTreeMap<u64, u64>,
}

impl QueryRuntime {
    pub(crate) fn new() -> Self {
        Self {
            states: Vec::new(),
            pending: BTreeMap::new(),
            last_serial: 0,
            retired_generations: BTreeMap::new(),
        }
    }

    /// Resets live query states after an abort while keeping the serial
    /// high-watermark so previously emitted request ids stay stale forever.
    pub(crate) fn reset_preserving_serials(&self) -> Self {
        let mut retired_generations = self.retired_generations.clone();
        for state in &self.states {
            record_retired_generation(
                &mut retired_generations,
                state.serial,
                state.request_generation,
            );
        }
        Self {
            states: Vec::new(),
            pending: BTreeMap::new(),
            last_serial: self.last_serial,
            retired_generations,
        }
    }

    pub(crate) fn serial_high_watermark(&self) -> u64 {
        self.last_serial
    }

    /// Keeps the serial high-watermark monotonic across aborted operations
    /// whose working runtime allocated fresh query-state serials.
    pub(crate) fn absorb_serial_high_watermark(&mut self, serial: u64) {
        self.last_serial = self.last_serial.max(serial.min(MAX_QUERY_SERIAL));
    }

    fn allocate_serial(&mut self) -> u64 {
        let serial = self
            .last_serial
            .saturating_add(1)
            .clamp(1, MAX_QUERY_SERIAL);
        self.last_serial = self.last_serial.max(serial);
        serial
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
                let serial = self.allocate_serial();
                states.push(QueryRuntimeState::fresh(definition.clone(), serial));
                changed_flags.push(true);
            }
        }
        for (_, disposed) in old_by_name {
            if let Some(request_id) = disposed.pending_request {
                self.pending.remove(&request_id);
            }
            record_retired_generation(
                &mut self.retired_generations,
                disposed.serial,
                disposed.request_generation,
            );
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

    /// Resolves a live query request, silently discarding any superseded
    /// generation or retired query-state serial forever and classifying
    /// unknown, forged, or already-resolved ids as unknown.
    pub(crate) fn resolve(&mut self, request_id: RequestId, outcome: ToolOutcome) -> Resolution {
        let Some(decoded) = decode_query_request_id(request_id) else {
            return Resolution::Unknown;
        };
        let Some(index) = self
            .states
            .iter()
            .position(|state| state.serial == decoded.serial)
        else {
            return match self.retired_generations.get(&decoded.serial) {
                Some(&issued) if decoded.generation <= issued => Resolution::Stale,
                _ => Resolution::Unknown,
            };
        };
        let state = &self.states[index];
        if decoded.generation > state.request_generation {
            return Resolution::Unknown;
        }
        if decoded.generation < state.request_generation {
            return Resolution::Stale;
        }
        if state.pending_request != Some(request_id) {
            return Resolution::Unknown;
        }
        let Some(pending) = self.pending.remove(&request_id) else {
            return Resolution::Unknown;
        };
        let state = &mut self.states[index];
        state.pending_request = None;
        match outcome {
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
        }
        if self.states[index].request_generation >= MAX_ENCODED_GENERATION {
            record_retired_generation(
                &mut self.retired_generations,
                self.states[index].serial,
                self.states[index].request_generation,
            );
            let serial = self.allocate_serial();
            self.states[index].serial = serial;
            self.states[index].request_generation = 0;
        }
        self.states[index].generation = self.states[index].generation.saturating_add(1);
        self.states[index].request_generation += 1;
        self.states[index].tool_name = tool_name.clone();
        self.states[index].dependency_values = dependency_values;
        let generation = self.states[index].generation;
        let request_generation = self.states[index].request_generation;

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
        let request_id = encode_query_request_id(self.states[index].serial, request_generation);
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

fn record_retired_generation(
    retired_generations: &mut BTreeMap<u64, u64>,
    serial: u64,
    generation: u64,
) {
    let issued = retired_generations.entry(serial).or_insert(0);
    *issued = (*issued).max(generation);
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
