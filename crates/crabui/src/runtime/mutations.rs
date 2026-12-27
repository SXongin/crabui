//! Mutation runtime state, tool-call lifecycle, and public mutation status views.

use std::collections::{BTreeMap, HashMap};

use crate::diagnostics::{Diagnostic, DiagnosticSource, codes};
use crate::effects::{HostEffect, RequestId, ToolError, ToolKind, ToolOutcome, ToolRequest};
use crate::library::ValidatedLibrary;
use crate::parser::{EvalBudget, EvalState, MutationStatement, RuntimeProgram};
use crate::value::{Object, Value};

use super::config::RuntimeConfig;
use super::persisted::PersistedMessageState;
use super::queries::allocate_request_id;

/// Lifecycle status of one Mutation statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MutationState {
    /// The mutation has not run yet.
    Idle,
    /// A tool request is in flight.
    Loading,
    /// The last run succeeded.
    Success,
    /// The last run failed.
    Error,
}

impl MutationState {
    /// Lowercase wire string for this state (`idle`, `loading`, `success`,
    /// `error`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Loading => "loading",
            Self::Success => "success",
            Self::Error => "error",
        }
    }
}

/// Structured mutation failure stored in the mutation result `error` field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutationError {
    code: String,
    message: String,
}

impl MutationError {
    pub(crate) fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    /// Stable error code (`tool-not-found`, `tool-error`, `mcp-error`, or
    /// `runtime-error`).
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Deterministic English failure message preserving host tool messages.
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Read-only status view of one Mutation statement in a runtime snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct MutationStatus {
    name: String,
    tool: Option<String>,
    state: MutationState,
    data: Value,
    error: Option<MutationError>,
}

impl MutationStatus {
    pub(crate) fn new(
        name: String,
        tool: Option<String>,
        state: MutationState,
        data: Value,
        error: Option<MutationError>,
    ) -> Self {
        Self {
            name,
            tool,
            state,
            data,
            error,
        }
    }

    /// Mutation statement identifier.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Mutation statement identifier.
    ///
    /// Alias for [`MutationStatus::name`].
    pub fn statement_id(&self) -> &str {
        &self.name
    }

    /// Last evaluated tool name, when the mutation has run or attempted a run.
    pub fn tool(&self) -> Option<&str> {
        self.tool.as_deref()
    }

    /// Lifecycle state of this mutation.
    pub fn status(&self) -> MutationState {
        self.state
    }

    /// Lifecycle state of this mutation.
    ///
    /// Alias for [`MutationStatus::status`].
    pub fn state(&self) -> MutationState {
        self.state
    }

    /// Whether the mutation is idle.
    pub fn is_idle(&self) -> bool {
        self.state == MutationState::Idle
    }

    /// Whether a mutation tool request is in flight.
    pub fn is_loading(&self) -> bool {
        self.state == MutationState::Loading
    }

    /// Whether the last mutation run succeeded.
    pub fn is_success(&self) -> bool {
        self.state == MutationState::Success
    }

    /// Whether the last mutation run failed.
    pub fn is_error(&self) -> bool {
        self.state == MutationState::Error
    }

    /// Latest success data, or null before any success or after a failure.
    pub fn data(&self) -> &Value {
        &self.data
    }

    /// Structured failure data when the mutation is in the error state.
    pub fn error(&self) -> Option<&MutationError> {
        self.error.as_ref()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct MutationRuntimeState {
    definition: MutationStatement,
    tool_name: Option<String>,
    state: MutationState,
    data: Value,
    error: Option<MutationError>,
    diagnostics: Vec<Diagnostic>,
    evaluation_diagnostics: Vec<Diagnostic>,
    pending_request: Option<RequestId>,
}

impl MutationRuntimeState {
    pub(crate) fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub(crate) fn evaluation_diagnostics(&self) -> &[Diagnostic] {
        &self.evaluation_diagnostics
    }

    pub(crate) fn status_view(&self) -> MutationStatus {
        MutationStatus::new(
            self.definition.name().to_owned(),
            self.tool_name.clone(),
            self.state,
            self.data.clone(),
            self.error.clone(),
        )
    }

    fn fresh(definition: MutationStatement) -> Self {
        Self {
            definition,
            tool_name: None,
            state: MutationState::Idle,
            data: Value::Null,
            error: None,
            diagnostics: Vec::new(),
            evaluation_diagnostics: Vec::new(),
            pending_request: None,
        }
    }

    fn result_value(&self) -> Value {
        let mut object = Object::with_capacity(3);
        object.insert("status", Value::String(self.state.as_str().to_owned()));
        object.insert("data", self.data.clone());
        let error = match &self.error {
            Some(error) => {
                let mut payload = Object::with_capacity(2);
                payload.insert("code", Value::String(error.code.clone()));
                payload.insert("message", Value::String(error.message.clone()));
                Value::Object(payload)
            }
            None => Value::Null,
        };
        object.insert("error", error);
        Value::Object(object)
    }

    fn set_error(
        &mut self,
        code: impl Into<String>,
        message: impl Into<String>,
        diagnostics: Vec<Diagnostic>,
    ) {
        let code = code.into();
        let message = message.into();
        self.state = MutationState::Error;
        self.data = Value::Null;
        self.error = Some(MutationError::new(code, message));
        self.diagnostics = diagnostics;
        self.evaluation_diagnostics.clear();
        self.pending_request = None;
    }
}

#[derive(Debug, Clone)]
struct PendingMutation {
    name: String,
    tool: String,
}

/// Outcome of resolving one request id against the live mutation set.
#[derive(Debug, Clone)]
pub(crate) enum MutationResolution {
    /// The request id is unknown or already resolved.
    Unknown,
    /// A live mutation run succeeded and stored its value.
    Success,
    /// A live mutation run failed and stored a structured error.
    Failure,
}

/// Outcome of starting one mutation run.
///
/// The three outcomes are exhaustive so callers cannot mistake a failed or
/// limit-aborted start for a run that produced a pending request id and fall
/// through to later plan steps.
pub(crate) enum MutationStart {
    /// The mutation entered `Loading` and emitted one host tool call.
    Started {
        effects: Vec<HostEffect>,
        request_id: RequestId,
    },
    /// The mutation failed before dispatch (for example, a missing catalog
    /// tool or invalid arguments) and left no pending request.
    Failed { diagnostics: Vec<Diagnostic> },
    /// Mutation tool or argument evaluation exceeded the step budget.
    LimitExceeded { diagnostics: Vec<Diagnostic> },
}

impl MutationStart {
    fn started(effects: Vec<HostEffect>, request_id: RequestId) -> Self {
        Self::Started {
            effects,
            request_id,
        }
    }

    fn failed(diagnostics: Vec<Diagnostic>) -> Self {
        Self::Failed { diagnostics }
    }

    fn limit_exceeded(diagnostics: Vec<Diagnostic>) -> Self {
        Self::LimitExceeded { diagnostics }
    }
}

/// Ephemeral Mutation lifecycle state owned by one live session.
#[derive(Debug, Clone, Default)]
pub(crate) struct MutationRuntime {
    states: Vec<MutationRuntimeState>,
    pending: BTreeMap<RequestId, PendingMutation>,
}

impl MutationRuntime {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn states(&self) -> &[MutationRuntimeState] {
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
            results.insert(state.definition.name().to_owned(), state.result_value());
        }
        results
    }

    /// Reconciles mutation states with the effective program definitions,
    /// pruning removed mutations and returning changed definitions to idle.
    /// Returns `true` when an existing state was reset or removed.
    pub(crate) fn synchronize(&mut self, definitions: &[MutationStatement]) -> bool {
        let mut old_by_name: HashMap<String, MutationRuntimeState> = self
            .states
            .drain(..)
            .map(|state| (state.definition.name().to_owned(), state))
            .collect();
        let mut states = Vec::with_capacity(definitions.len());
        let mut changed_existing = false;
        for definition in definitions {
            if let Some(mut state) = old_by_name.remove(definition.name()) {
                if state.definition.same_definition(definition) {
                    state.definition = definition.clone();
                    states.push(state);
                } else {
                    if let Some(request_id) = state.pending_request {
                        self.pending.remove(&request_id);
                    }
                    changed_existing = true;
                    states.push(MutationRuntimeState::fresh(definition.clone()));
                }
            } else {
                states.push(MutationRuntimeState::fresh(definition.clone()));
            }
        }
        for (_, disposed) in old_by_name {
            if let Some(request_id) = disposed.pending_request {
                self.pending.remove(&request_id);
            }
            if disposed.state != MutationState::Idle {
                changed_existing = true;
            }
        }
        self.states = states;
        changed_existing
    }

    /// Resolves a live mutation request, storing success data or a mapped
    /// tool failure and classifying unknown/already-resolved ids.
    pub(crate) fn resolve(
        &mut self,
        request_id: RequestId,
        outcome: ToolOutcome,
    ) -> MutationResolution {
        let Some(pending) = self.pending.remove(&request_id) else {
            return MutationResolution::Unknown;
        };
        let Some(index) = self
            .states
            .iter()
            .position(|state| state.definition.name() == pending.name)
        else {
            return MutationResolution::Unknown;
        };
        if self.states[index].pending_request != Some(request_id) {
            return MutationResolution::Unknown;
        }
        self.states[index].pending_request = None;
        match outcome {
            ToolOutcome::Success(value) => {
                self.states[index].state = MutationState::Success;
                self.states[index].data = value;
                self.states[index].error = None;
                self.states[index].diagnostics.clear();
                MutationResolution::Success
            }
            ToolOutcome::Error(error) => {
                let diagnostic = mutation_error_diagnostic(&pending.name, &pending.tool, &error);
                let code = diagnostic.code().to_owned();
                let message = diagnostic.message().to_owned();
                let state = &mut self.states[index];
                let mut diagnostics = std::mem::take(&mut state.evaluation_diagnostics);
                extend_unique_diagnostics(&mut diagnostics, std::slice::from_ref(&diagnostic));
                state.set_error(code, message, diagnostics);
                MutationResolution::Failure
            }
        }
    }

    fn limit_exceeded_start(
        &mut self,
        index: usize,
        name: &str,
        mut diagnostics: Vec<Diagnostic>,
    ) -> MutationStart {
        let message = format!("mutation \"{name}\" evaluation exceeds the step limit");
        let has_limit = diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED);
        if !has_limit {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticSource::Mutation,
                    codes::LIMIT_EXCEEDED,
                    message.clone(),
                )
                .with_statement_id(name),
            );
        }
        self.states[index].set_error(codes::LIMIT_EXCEEDED, message, diagnostics.clone());
        MutationStart::limit_exceeded(diagnostics)
    }

    /// Starts one mutation run, evaluating tool/args against `seed` and
    /// checking the ordered case-sensitive catalog.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn begin(
        &mut self,
        name: &str,
        program: &RuntimeProgram,
        library: &ValidatedLibrary,
        config: &RuntimeConfig,
        persisted: &mut PersistedMessageState,
        seed: &EvalState,
        next_request_id: &mut u64,
        budget: &mut EvalBudget,
    ) -> Option<MutationStart> {
        let index = self
            .states
            .iter()
            .position(|state| state.definition.name() == name)?;
        let definition = self.states[index].definition.clone();

        if self.states[index].pending_request.is_some() {
            let diagnostic = Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                format!("mutation \"{name}\" is already loading"),
            )
            .with_statement_id(name);
            return Some(MutationStart::failed(vec![diagnostic]));
        }

        let tool_eval = program.evaluate_mutation_tool(
            &definition,
            seed,
            library,
            &config.custom_functions,
            &config.limits,
            budget,
        );
        let mut evaluation_diagnostics = Vec::new();
        extend_unique_diagnostics(&mut evaluation_diagnostics, &tool_eval.diagnostics);
        let mut diagnostics = tool_eval.diagnostics;
        if tool_eval.limit_exceeded {
            return Some(self.limit_exceeded_start(index, name, diagnostics));
        }
        let tool_name = match &tool_eval.value {
            Value::String(tool) => Some(tool.clone()),
            _ => None,
        };
        self.states[index].tool_name = tool_name.clone();
        let tool_failure = if tool_name.is_none() {
            Some(MutationError::new(
                codes::RUNTIME_ERROR,
                "mutation tool name must evaluate to a string",
            ))
        } else if let Some(tool) = tool_name.as_deref() {
            if config.tools.contains(tool) {
                None
            } else {
                Some(MutationError::new(
                    codes::TOOL_NOT_FOUND,
                    format!("Unknown tool \"{tool}\""),
                ))
            }
        } else {
            None
        };
        if let Some(error) = tool_failure {
            persisted.merge_from_eval_state(&tool_eval.state);
            let diagnostic = match (error.code(), tool_name.as_deref()) {
                (codes::TOOL_NOT_FOUND, Some(tool)) => {
                    tool_not_found_diagnostic(name, tool, &config.tools)
                }
                (_, Some(tool)) if error.code() != codes::TOOL_NOT_FOUND => {
                    Diagnostic::new(DiagnosticSource::Mutation, error.code(), error.message())
                        .with_statement_id(name)
                        .with_tool_name(tool)
                }
                _ => Diagnostic::new(DiagnosticSource::Mutation, error.code(), error.message())
                    .with_statement_id(name),
            };
            diagnostics.push(diagnostic);
            self.states[index].set_error(error.code(), error.message(), diagnostics.clone());
            return Some(MutationStart::failed(diagnostics));
        }

        let tool = tool_name.expect("validated above");
        let args_eval = program.evaluate_mutation_arguments(
            &definition,
            &tool_eval.state,
            library,
            &config.custom_functions,
            &config.limits,
            budget,
        );
        extend_unique_diagnostics(&mut evaluation_diagnostics, &args_eval.diagnostics);
        diagnostics.extend(args_eval.diagnostics);
        if args_eval.limit_exceeded {
            return Some(self.limit_exceeded_start(index, name, diagnostics));
        }
        persisted.merge_from_eval_state(&tool_eval.state);
        persisted.merge_from_eval_state(&args_eval.state);

        let arguments = match args_eval.value {
            Value::Object(object) => Some(object),
            _ => None,
        };
        if arguments.is_none() {
            let error = MutationError::new(
                codes::RUNTIME_ERROR,
                "mutation arguments must evaluate to an object",
            );
            let diagnostic =
                Diagnostic::new(DiagnosticSource::Mutation, error.code(), error.message())
                    .with_statement_id(name)
                    .with_tool_name(tool.clone());
            diagnostics.push(diagnostic);
            self.states[index].set_error(error.code(), error.message(), diagnostics.clone());
            return Some(MutationStart::failed(diagnostics));
        }

        let arguments = arguments.expect("validated above");
        let request_id = allocate_request_id(next_request_id);
        self.states[index].evaluation_diagnostics = evaluation_diagnostics;
        self.states[index].pending_request = Some(request_id);
        self.states[index].state = MutationState::Loading;
        self.states[index].tool_name = Some(tool.clone());
        self.pending.insert(
            request_id,
            PendingMutation {
                name: name.to_owned(),
                tool: tool.clone(),
            },
        );
        Some(MutationStart::started(
            vec![HostEffect::ToolCall(ToolRequest {
                request_id,
                tool,
                arguments,
                kind: ToolKind::Mutation,
            })],
            request_id,
        ))
    }
}

fn extend_unique_diagnostics(target: &mut Vec<Diagnostic>, diagnostics: &[Diagnostic]) {
    for diagnostic in diagnostics {
        if !target.contains(diagnostic) {
            target.push(diagnostic.clone());
        }
    }
}

fn mutation_error_diagnostic(mutation: &str, tool: &str, error: &ToolError) -> Diagnostic {
    let code = if error.code.as_deref() == Some(codes::MCP_ERROR) {
        codes::MCP_ERROR
    } else {
        codes::TOOL_ERROR
    };
    Diagnostic::new(DiagnosticSource::Mutation, code, error.message.clone())
        .with_statement_id(mutation)
        .with_tool_name(tool)
}

fn tool_not_found_diagnostic(
    mutation: &str,
    tool: &str,
    catalog: &crate::effects::ToolCatalog,
) -> Diagnostic {
    let names = catalog.iter().collect::<Vec<_>>().join(", ");
    Diagnostic::new(
        DiagnosticSource::Mutation,
        codes::TOOL_NOT_FOUND,
        format!("Unknown tool \"{tool}\""),
    )
    .with_statement_id(mutation)
    .with_tool_name(tool)
    .with_hint(format!("Available tools: {names}"))
}
