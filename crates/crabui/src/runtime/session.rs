//! Per-message runtime sessions and revision transitions.

use std::sync::Arc;

use crate::diagnostics::{Diagnostic, DiagnosticSource, codes};
use crate::effects::{Command, HostEffect, HostEvent, HostEventKind, RequestId, ToolOutcome};
use crate::library::ValidatedLibrary;
use crate::parser::{
    ActionPlan, ActionStep, ComponentInstance, EvalBudget, EvalState, EvaluatedTree, InstancePath,
    Node, ProgramSnapshot, QueryStatement, RuntimeProgram, StreamParser,
    merge_statements_with_options, parse_with_state_and_limits_and_budget,
};
use crate::value::{Object, Value};

use super::RuntimeMode;
use super::config::RuntimeConfig;
use super::forms::{Analysis, FormEntry, ValidationIssue};
use super::mutations::{MutationResolution, MutationRuntime, MutationStart};
use super::persisted::PersistedMessageState;
use super::profile::FieldComponentProfile;
use super::queries::{
    QueryFetchOutcome, QueryRuntime, QueryStatus, Resolution, query_limit_diagnostics,
};
use super::snapshot::{RuntimeOutcome, RuntimeSnapshot};

/// A per-message runtime session.
///
/// A session is opened in [`RuntimeMode::Streaming`] or
/// [`RuntimeMode::Ready`] from a [`Runtime`](super::Runtime). Each accepted
/// mutating operation commits exactly one new revision and returns a
/// [`RuntimeOutcome`]; invalid mode transitions and unsupported commands are
/// diagnostic no-ops that leave the snapshot and revision unchanged.
#[derive(Debug)]
pub struct Session {
    library: ValidatedLibrary,
    config: RuntimeConfig,
    mode: RuntimeMode,
    revision: u64,
    source: String,
    stream: Option<StreamParser>,
    snapshot: RuntimeSnapshot,
    persisted: PersistedMessageState,
    runtime_program: Arc<RuntimeProgram>,
    queries: QueryRuntime,
    mutations: MutationRuntime,
    suspended: Option<SuspendedPlan>,
    next_request_id: u64,
}

#[derive(Debug, Clone)]
struct SuspendedPlan {
    remaining: Vec<ActionStep>,
    request_id: RequestId,
    location: InstancePath,
}

/// Result of running an action plan through its remaining steps.
///
/// A plan either commits one revision, or aborts atomically before committing
/// (for example when a step exceeds the evaluation limit). Callers decide how
/// to surface an abort; resuming a mutation commits the resolved mutation as
/// its own revision instead of restoring or orphaning the suspended plan.
enum PlanRunOutcome {
    Committed(RuntimeOutcome),
    Aborted(RuntimeOutcome),
}

impl Session {
    pub(crate) fn streaming(
        library: ValidatedLibrary,
        config: RuntimeConfig,
    ) -> (Self, RuntimeOutcome) {
        let stream = StreamParser::with_limits_and_functions(
            &library,
            &config.limits,
            &config.custom_functions,
        );
        let snapshot = empty_snapshot(RuntimeMode::Streaming, 0);
        let outcome = RuntimeOutcome {
            effects: Vec::new(),
            events: Vec::new(),
            diagnostics: Vec::new(),
            mode: RuntimeMode::Streaming,
            revision: 0,
        };
        let session = Self {
            library,
            config,
            mode: RuntimeMode::Streaming,
            revision: 0,
            source: String::new(),
            stream: Some(stream),
            snapshot,
            persisted: PersistedMessageState::default(),
            runtime_program: Arc::new(RuntimeProgram::default()),
            queries: QueryRuntime::new(),
            mutations: MutationRuntime::new(),
            suspended: None,
            next_request_id: 1,
        };
        (session, outcome)
    }

    pub(crate) fn ready(
        library: ValidatedLibrary,
        config: RuntimeConfig,
        source: &str,
        persisted: PersistedMessageState,
    ) -> (Self, RuntimeOutcome) {
        let mut persisted = persisted;
        persisted.mark_loaded_non_pristine();
        let seed = persisted.eval_state();
        let mut budget = EvalBudget::new(&config.limits);
        let program = parse_program(&library, &config, source, &seed, &mut budget);
        let snapshot = empty_snapshot(RuntimeMode::Ready, 0);
        let mut session = Self {
            library,
            config,
            mode: RuntimeMode::Ready,
            revision: 0,
            source: source.to_owned(),
            stream: None,
            snapshot,
            persisted,
            runtime_program: Arc::new(RuntimeProgram::default()),
            queries: QueryRuntime::new(),
            mutations: MutationRuntime::new(),
            suspended: None,
            next_request_id: 1,
        };
        let persisted = session.persisted.clone();
        let next_request_id = session.next_request_id;
        let outcome = session.commit_ready(
            program,
            QueryRuntime::new(),
            MutationRuntime::new(),
            persisted,
            next_request_id,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            0,
            &mut budget,
        );
        (session, outcome)
    }

    /// Appends a streaming chunk and renders the staged/implicit-closing
    /// snapshot.
    ///
    /// Rejected with a diagnostic no-op when the session is not in Streaming
    /// mode.
    pub fn push_source(&mut self, chunk: &str) -> RuntimeOutcome {
        if self.mode != RuntimeMode::Streaming {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "push_source is only valid in Streaming mode",
            ));
        }
        let seed = self.persisted.eval_state();
        let Some(stream) = self.stream.as_mut() else {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "streaming parser is unavailable",
            ));
        };
        stream.set_runtime_state(seed);
        let snapshot = stream.push(chunk);
        let program = snapshot.program().clone();
        let accepted = stream.source();
        let start = if accepted.starts_with(&self.source) {
            self.source.len()
        } else {
            self.source.clear();
            0
        };
        self.source.push_str(&accepted[start..]);
        self.commit_streaming(program)
    }

    /// Promotes a Streaming session to Ready and finalizes the pending tail.
    ///
    /// Rejected with a diagnostic no-op when the session is already Ready.
    pub fn finish_source(&mut self) -> RuntimeOutcome {
        if self.mode != RuntimeMode::Streaming {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "finish_source is only valid once from Streaming mode",
            ));
        }
        let seed = self.persisted.eval_state();
        let Some(mut stream) = self.stream.take() else {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "streaming parser is unavailable",
            ));
        };
        stream.set_runtime_state(seed);
        let source = stream.source().to_owned();
        self.source = source;
        let mut budget = EvalBudget::new(&self.config.limits);
        let program = stream.finish_with_budget(&mut budget);
        let persisted = PersistedMessageState::default();
        let next_request_id = self.next_request_id;
        let next_revision = self.revision.saturating_add(1);
        self.commit_ready(
            program,
            QueryRuntime::new(),
            MutationRuntime::new(),
            persisted,
            next_request_id,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            next_revision,
            &mut budget,
        )
    }

    /// Replaces the full Ready source and re-evaluates it.
    ///
    /// Rejected with a diagnostic no-op outside Ready mode.
    pub fn replace_source(&mut self, source: &str) -> RuntimeOutcome {
        if self.mode != RuntimeMode::Ready {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "replace_source is only valid in Ready mode",
            ));
        }
        if self.suspended.is_some() {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "replace_source is rejected while a mutation plan is suspended",
            ));
        }
        let queries = self.queries.clone();
        let mut mutations = self.mutations.clone();
        let mut budget = EvalBudget::new(&self.config.limits);
        let seed = self.eval_seed(&self.persisted, &queries, &mutations);
        let mut program = parse_program(&self.library, &self.config, source, &seed, &mut budget);
        let definitions = program.runtime_program().mutations().to_vec();
        if mutations.synchronize(&definitions) {
            let seed = self.eval_seed(&self.persisted, &queries, &mutations);
            program = parse_program(&self.library, &self.config, source, &seed, &mut budget);
        }
        self.source = source.to_owned();
        let persisted = self.persisted.clone();
        let next_request_id = self.next_request_id;
        let next_revision = self.revision.saturating_add(1);
        self.commit_ready(
            program,
            queries,
            mutations,
            persisted,
            next_request_id,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            next_revision,
            &mut budget,
        )
    }

    /// Merges an incremental edit patch into the Ready source and
    /// re-evaluates the merged program.
    ///
    /// Rejected with a diagnostic no-op outside Ready mode.
    pub fn apply_edit(&mut self, patch: &str) -> RuntimeOutcome {
        if self.mode != RuntimeMode::Ready {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "apply_edit is only valid in Ready mode",
            ));
        }
        if self.suspended.is_some() {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "apply_edit is rejected while a mutation plan is suspended",
            ));
        }
        let queries = self.queries.clone();
        let mut mutations = self.mutations.clone();
        let mut budget = EvalBudget::new(&self.config.limits);
        let seed = self.eval_seed(&self.persisted, &queries, &mutations);
        let merged = merge_statements_with_options(
            &self.source,
            patch,
            &self.library,
            &self.config.limits,
            &self.config.custom_functions,
            &seed,
            &mut budget,
        );
        let fatal = merged.is_fatal();
        if !fatal {
            self.source = merged.merged_source().to_owned();
        }
        let mut program = merged.program().clone();
        if !fatal {
            let definitions = program.runtime_program().mutations().to_vec();
            if mutations.synchronize(&definitions) {
                let seed = self.eval_seed(&self.persisted, &queries, &mutations);
                program = parse_program(
                    &self.library,
                    &self.config,
                    &self.source,
                    &seed,
                    &mut budget,
                );
            }
        }
        let persisted = self.persisted.clone();
        let next_request_id = self.next_request_id;
        let next_revision = self.revision.saturating_add(1);
        self.commit_ready(
            program,
            queries,
            mutations,
            persisted,
            next_request_id,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            next_revision,
            &mut budget,
        )
    }

    /// Dispatches one typed host command from Ready mode.
    ///
    /// Unknown or unsupported targets are diagnostic no-ops. Dispatching in
    /// Streaming mode is a diagnostic no-op.
    pub fn dispatch(&mut self, command: Command) -> RuntimeOutcome {
        if self.mode != RuntimeMode::Ready {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "dispatch is only valid in Ready mode",
            ));
        }
        match command {
            Command::FieldChange { target, value } => self.field_change(target, value),
            Command::TriggerAction { component } => self.trigger_action(component),
            Command::SubmitForm { form, patch } => self.submit_form(form, patch),
            Command::ResolveTool {
                request_id,
                outcome,
            } => self.resolve_tool(request_id, outcome),
            Command::Refresh { query } => self.refresh_query(&query),
        }
    }

    fn resolve_tool(&mut self, request_id: RequestId, outcome: ToolOutcome) -> RuntimeOutcome {
        if self
            .suspended
            .as_ref()
            .is_some_and(|plan| plan.request_id == request_id)
        {
            let suspended = self.suspended.take().expect("suspended plan checked above");
            let mut mutations = self.mutations.clone();
            match mutations.resolve(request_id, outcome) {
                MutationResolution::Success => {
                    let resolved_mutations = mutations.clone();
                    // Any allowed re-render while the plan was suspended (for
                    // example resolving a pending query) may have changed form
                    // names, field membership, and query-derived field values,
                    // so re-derive form analysis from the current tree before
                    // resuming remaining steps and emitting their events.
                    let analysis =
                        Analysis::new(self.snapshot.evaluated_tree(), &self.config.profile);
                    let form_index = analysis.nearest_form_for(&suspended.location);
                    let mut plan_budget = EvalBudget::new(&self.config.limits);
                    match self.run_plan_steps(
                        suspended.remaining,
                        &suspended.location,
                        &analysis,
                        form_index,
                        self.persisted.clone(),
                        self.queries.clone(),
                        mutations,
                        self.next_request_id,
                        &mut plan_budget,
                        true,
                    ) {
                        PlanRunOutcome::Committed(outcome) => return outcome,
                        PlanRunOutcome::Aborted(aborted) => {
                            // The remaining plan aborted without committing
                            // (for example a step exceeded the evaluation
                            // limit). Commit the resolved mutation success as
                            // its own revision and leave the suspended plan
                            // cleared, with no partial plan state or events.
                            let persisted = self.persisted.clone();
                            let next_request_id = self.next_request_id;
                            let queries = self.queries.clone();
                            let seed = self.eval_seed(&persisted, &queries, &resolved_mutations);
                            let mut commit_budget = EvalBudget::new(&self.config.limits);
                            let program = parse_program(
                                &self.library,
                                &self.config,
                                &self.source,
                                &seed,
                                &mut commit_budget,
                            );
                            let next_revision = self.revision.saturating_add(1);
                            return self.commit_ready(
                                program,
                                queries,
                                resolved_mutations,
                                persisted,
                                next_request_id,
                                Vec::new(),
                                Vec::new(),
                                aborted.diagnostics,
                                next_revision,
                                &mut commit_budget,
                            );
                        }
                    }
                }
                MutationResolution::Failure => {
                    let persisted = self.persisted.clone();
                    let next_request_id = self.next_request_id;
                    let queries = self.queries.clone();
                    let mut budget = EvalBudget::new(&self.config.limits);
                    let seed = self.eval_seed(&persisted, &queries, &mutations);
                    let program = parse_program(
                        &self.library,
                        &self.config,
                        &self.source,
                        &seed,
                        &mut budget,
                    );
                    let next_revision = self.revision.saturating_add(1);
                    return self.commit_ready(
                        program,
                        queries,
                        mutations,
                        persisted,
                        next_request_id,
                        Vec::new(),
                        Vec::new(),
                        Vec::new(),
                        next_revision,
                        &mut budget,
                    );
                }
                MutationResolution::Unknown => {
                    self.suspended = Some(suspended);
                    return self.noop(Diagnostic::new(
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!("unknown tool request \"{request_id}\""),
                    ));
                }
            }
        }
        let mut queries = self.queries.clone();
        match queries.resolve(request_id, outcome) {
            Resolution::Stale => {
                self.queries = queries;
                RuntimeOutcome {
                    effects: Vec::new(),
                    events: Vec::new(),
                    diagnostics: Vec::new(),
                    mode: self.mode,
                    revision: self.revision,
                }
            }
            Resolution::Unknown => self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                format!("unknown tool request \"{request_id}\""),
            )),
            Resolution::Resolved => {
                let mutations = self.mutations.clone();
                let persisted = self.persisted.clone();
                let next_request_id = self.next_request_id;
                let mut budget = EvalBudget::new(&self.config.limits);
                let seed = self.eval_seed(&persisted, &queries, &mutations);
                let program = parse_program(
                    &self.library,
                    &self.config,
                    &self.source,
                    &seed,
                    &mut budget,
                );
                let next_revision = self.revision.saturating_add(1);
                self.commit_ready(
                    program,
                    queries,
                    mutations,
                    persisted,
                    next_request_id,
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    next_revision,
                    &mut budget,
                )
            }
        }
    }

    fn refresh_query(&mut self, query_name: &str) -> RuntimeOutcome {
        if !self.queries.contains(query_name) {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                format!("unknown query \"{query_name}\""),
            ));
        }
        let mut queries = self.queries.clone();
        let mutations = self.mutations.clone();
        let mutation_results = mutations.latest_results();
        let mut persisted = self.persisted.clone();
        let next_request_id = self.next_request_id;
        let mut budget = EvalBudget::new(&self.config.limits);
        let effects = match queries.force_fetch(
            query_name,
            &self.runtime_program,
            &self.library,
            &self.config,
            &mut persisted,
            &mutation_results,
            &mut budget,
        ) {
            Some(QueryFetchOutcome::Effects(effects)) => effects,
            Some(QueryFetchOutcome::LimitExceeded(diagnostics)) => {
                let next_revision = self.revision.saturating_add(1);
                return self.commit_query_limit_abort(diagnostics, next_revision);
            }
            None => Vec::new(),
        };
        let seed = self.eval_seed(&persisted, &queries, &mutations);
        let program = parse_program(
            &self.library,
            &self.config,
            &self.source,
            &seed,
            &mut budget,
        );
        let next_revision = self.revision.saturating_add(1);
        self.commit_ready(
            program,
            queries,
            mutations,
            persisted,
            next_request_id,
            effects,
            Vec::new(),
            Vec::new(),
            next_revision,
            &mut budget,
        )
    }

    fn field_change(&mut self, target: InstancePath, value: Value) -> RuntimeOutcome {
        if self.suspended.is_some() {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "field changes are rejected while a mutation plan is suspended",
            ));
        }
        let analysis = Analysis::new(self.snapshot.evaluated_tree(), &self.config.profile);
        let scope_path = analysis.scope_path_for(&target);
        let resolved = {
            let tree = self.snapshot.evaluated_tree();
            let Some(component) = find_component(tree.root(), &target) else {
                return self.noop(
                    Diagnostic::new(
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!("unknown field instance \"{target}\""),
                    )
                    .with_path(target.as_str()),
                );
            };
            let Some(descriptor) = self.config.profile.field_component(component.component())
            else {
                return self.noop(
                    Diagnostic::new(
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!("instance \"{target}\" is not a field component"),
                    )
                    .with_path(target.as_str()),
                );
            };
            let binding = if descriptor.bindable() {
                match component.prop(descriptor.value_prop()) {
                    Some(Node::Binding(binding)) => Some(binding.name().to_owned()),
                    _ => None,
                }
            } else {
                None
            };
            let name = if descriptor.name_from_binding() {
                binding
                    .as_deref()
                    .map(|target| target.strip_prefix('$').unwrap_or(target).to_owned())
            } else {
                field_name(component, descriptor).map(str::to_owned)
            };
            let Some(name) = name else {
                return self.noop(
                    Diagnostic::new(
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!("field instance \"{target}\" has no valid field name"),
                    )
                    .with_path(target.as_str()),
                );
            };
            (name, binding)
        };
        let (name, binding) = resolved;
        let mut persisted = self.persisted.clone();
        persisted.set_field_value(&scope_path, &name, value.clone());
        if let Some(variable) = binding {
            persisted.write_state(&variable, value.clone());
            analysis.sync_bound_field_slots(&mut persisted, &variable, &value);
        }
        let queries = self.queries.clone();
        let mutations = self.mutations.clone();
        let mut budget = EvalBudget::new(&self.config.limits);
        let seed = self.eval_seed(&persisted, &queries, &mutations);
        let program = parse_program(
            &self.library,
            &self.config,
            &self.source,
            &seed,
            &mut budget,
        );
        let next_revision = self.revision.saturating_add(1);
        self.commit_ready(
            program,
            queries,
            mutations,
            persisted,
            self.next_request_id,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            next_revision,
            &mut budget,
        )
    }

    fn trigger_action(&mut self, component_path: InstancePath) -> RuntimeOutcome {
        if self.suspended.is_some() {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "actions are rejected while a mutation plan is suspended",
            ));
        }
        let analysis = Analysis::new(self.snapshot.evaluated_tree(), &self.config.profile);
        let form_index = analysis.nearest_form_for(&component_path);
        let prop = {
            let tree = self.snapshot.evaluated_tree();
            let Some(component) = find_component(tree.root(), &component_path) else {
                return self.noop(
                    Diagnostic::new(
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!("unknown action instance \"{component_path}\""),
                    )
                    .with_path(component_path.as_str()),
                );
            };
            let Some(prop) = self.config.profile.trigger_action(component.component()) else {
                return self.noop(
                    Diagnostic::new(
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!("component instance \"{component_path}\" has no trigger action"),
                    )
                    .with_path(component_path.as_str()),
                );
            };
            prop.to_owned()
        };
        if let Some(index) = form_index {
            // Every form-scoped action is validation-gated before any steps
            // run (ADR 0005, issue #17).
            let issues = analysis.validate_form(index, &self.persisted, &self.config.limits);
            if !issues.is_empty() {
                return self.noop(validation_failed_diagnostic(
                    &analysis.forms[index],
                    &issues,
                ));
            }
        }
        let Some(plan) = self
            .runtime_program
            .action_plan(component_path.as_str(), &prop)
            .cloned()
        else {
            return self.noop(
                Diagnostic::new(
                    DiagnosticSource::Runtime,
                    codes::RUNTIME_ERROR,
                    format!(
                        "component instance \"{component_path}\" has no valid action prop \"{prop}\""
                    ),
                )
                .with_path(component_path.as_str()),
            );
        };
        self.execute_plan(
            &plan,
            &component_path,
            &analysis,
            form_index,
            self.persisted.clone(),
        )
    }

    /// Applies a field-name-keyed submit patch before validation-gating the
    /// form descriptor action (field-name patches are a deliberate deviation
    /// recorded in ADR 0005 and issue #17).
    fn submit_form(&mut self, form_path: InstancePath, patch: Object) -> RuntimeOutcome {
        if self.suspended.is_some() {
            return self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                "form submission is rejected while a mutation plan is suspended",
            ));
        }
        let analysis = Analysis::new(self.snapshot.evaluated_tree(), &self.config.profile);
        let Some(form_index) = analysis.form_index(&form_path) else {
            return self.noop(
                Diagnostic::new(
                    DiagnosticSource::Runtime,
                    codes::RUNTIME_ERROR,
                    format!("unknown form instance \"{form_path}\""),
                )
                .with_path(form_path.as_str()),
            );
        };
        if analysis.forms[form_index].name.is_none() {
            return self.noop(
                Diagnostic::new(
                    DiagnosticSource::Runtime,
                    codes::RUNTIME_ERROR,
                    format!("form instance \"{form_path}\" has no valid form name"),
                )
                .with_path(form_path.as_str()),
            );
        }
        let mut working = self.persisted.clone();
        let mut wrote_field = false;
        for &field_index in &analysis.forms[form_index].field_indices {
            let field = &analysis.fields[field_index];
            let Some(value) = patch.get(&field.name) else {
                continue;
            };
            working.set_field_value(&field.scope_path, &field.name, value.clone());
            if let Some(variable) = &field.target_variable {
                working.write_state(variable, value.clone());
                analysis.sync_bound_field_slots(&mut working, variable, value);
            }
            wrote_field = true;
        }
        let issues = analysis.validate_form(form_index, &working, &self.config.limits);
        if !issues.is_empty() {
            let diagnostic = validation_failed_diagnostic(&analysis.forms[form_index], &issues);
            if wrote_field {
                let queries = self.queries.clone();
                let mutations = self.mutations.clone();
                let mut budget = EvalBudget::new(&self.config.limits);
                let seed = self.eval_seed(&working, &queries, &mutations);
                let program = parse_program(
                    &self.library,
                    &self.config,
                    &self.source,
                    &seed,
                    &mut budget,
                );
                let next_revision = self.revision.saturating_add(1);
                // An invalid submit stores its pending values and re-renders,
                // but must not synchronize queries: dependency changes are
                // deferred so no fetch effect is emitted until a later valid
                // commit.
                let outcome = self.commit_ready_without_query_sync(
                    program,
                    queries,
                    mutations,
                    working,
                    self.next_request_id,
                    Vec::new(),
                    Vec::new(),
                    vec![diagnostic],
                    next_revision,
                    &mut budget,
                );
                return outcome;
            }
            return self.noop(diagnostic);
        }
        let plan = analysis.forms[form_index]
            .action_prop
            .as_deref()
            .and_then(|prop| self.runtime_program.action_plan(form_path.as_str(), prop))
            .cloned();
        if let Some(plan) = plan {
            return self.execute_plan(&plan, &form_path, &analysis, Some(form_index), working);
        }
        let queries = self.queries.clone();
        let mutations = self.mutations.clone();
        let mut budget = EvalBudget::new(&self.config.limits);
        let seed = self.eval_seed(&working, &queries, &mutations);
        let program = parse_program(
            &self.library,
            &self.config,
            &self.source,
            &seed,
            &mut budget,
        );
        let next_revision = self.revision.saturating_add(1);
        self.commit_ready(
            program,
            queries,
            mutations,
            working,
            self.next_request_id,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            next_revision,
            &mut budget,
        )
    }

    fn execute_plan(
        &mut self,
        plan: &ActionPlan,
        location: &InstancePath,
        analysis: &Analysis,
        form_index: Option<usize>,
        working: PersistedMessageState,
    ) -> RuntimeOutcome {
        let mut budget = EvalBudget::new(&self.config.limits);
        match self.run_plan_steps(
            plan.steps.clone(),
            location,
            analysis,
            form_index,
            working,
            self.queries.clone(),
            self.mutations.clone(),
            self.next_request_id,
            &mut budget,
            false,
        ) {
            PlanRunOutcome::Committed(outcome) | PlanRunOutcome::Aborted(outcome) => outcome,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_plan_steps(
        &mut self,
        steps: Vec<ActionStep>,
        location: &InstancePath,
        analysis: &Analysis,
        form_index: Option<usize>,
        mut working: PersistedMessageState,
        mut working_queries: QueryRuntime,
        mut working_mutations: MutationRuntime,
        mut next_request_id: u64,
        budget: &mut EvalBudget,
        resuming: bool,
    ) -> PlanRunOutcome {
        let program = Arc::clone(&self.runtime_program);
        let form_path = form_index.map(|index| analysis.forms[index].instance_path.clone());
        let mut effects = Vec::new();
        let mut events = Vec::new();
        let mut diagnostics = Vec::new();
        for (index, step) in steps.iter().enumerate() {
            match step {
                ActionStep::Set(step) => {
                    let mut seed = working.eval_state();
                    seed.query_results = working_queries.latest_results();
                    seed.mutation_results = working_mutations.latest_results();
                    let evaluation = program.evaluate_set(
                        step,
                        &seed,
                        &self.library,
                        &self.config.custom_functions,
                        &self.config.limits,
                        budget,
                    );
                    diagnostics.extend(evaluation.diagnostics);
                    if evaluation.limit_exceeded {
                        return self.action_limit_abort(diagnostics, location);
                    }
                    if evaluation.unresolved {
                        continue;
                    }
                    working.replace_eval_state(&evaluation.state);
                    let value = evaluation.value;
                    working.write_state(step.target(), value.clone());
                    analysis.sync_bound_field_slots(&mut working, step.target(), &value);
                }
                ActionStep::Reset(step) => {
                    let mut seed = working.eval_state();
                    seed.query_results = working_queries.latest_results();
                    seed.mutation_results = working_mutations.latest_results();
                    let evaluation = program.evaluate_reset(
                        step,
                        &seed,
                        &self.library,
                        &self.config.custom_functions,
                        &self.config.limits,
                        budget,
                    );
                    diagnostics.extend(evaluation.diagnostics);
                    if evaluation.limit_exceeded {
                        return self.action_limit_abort(diagnostics, location);
                    }
                    working.replace_eval_state(&evaluation.state);
                    for (name, value) in evaluation.values {
                        working.write_state(&name, value.clone());
                        analysis.sync_bound_field_slots(&mut working, &name, &value);
                    }
                }
                ActionStep::Run { target } => {
                    if working_queries.contains(target) {
                        let mutation_results = working_mutations.latest_results();
                        match working_queries.force_fetch(
                            target,
                            &program,
                            &self.library,
                            &self.config,
                            &mut working,
                            &mutation_results,
                            budget,
                        ) {
                            Some(QueryFetchOutcome::Effects(fetch_effects)) => {
                                effects.extend(fetch_effects);
                            }
                            Some(QueryFetchOutcome::LimitExceeded(fetch_diagnostics)) => {
                                diagnostics.extend(fetch_diagnostics);
                                return self.action_limit_abort(diagnostics, location);
                            }
                            None => {}
                        }
                        continue;
                    }
                    if working_mutations.contains(target) {
                        let seed = {
                            let mut seed = working.eval_state();
                            seed.query_results = working_queries.latest_results();
                            seed.mutation_results = working_mutations.latest_results();
                            seed
                        };
                        let start = working_mutations
                            .begin(
                                target,
                                &program,
                                &self.library,
                                &self.config,
                                &mut working,
                                &seed,
                                &mut next_request_id,
                                budget,
                            )
                            .expect("mutation target checked above");
                        match start {
                            MutationStart::LimitExceeded {
                                diagnostics: start_diagnostics,
                            } => {
                                diagnostics.extend(start_diagnostics);
                                return self.action_limit_abort(diagnostics, location);
                            }
                            MutationStart::Started {
                                effects: start_effects,
                                request_id,
                            } => {
                                effects.extend(start_effects);
                                let seed =
                                    self.eval_seed(&working, &working_queries, &working_mutations);
                                let program_snapshot = parse_program(
                                    &self.library,
                                    &self.config,
                                    &self.source,
                                    &seed,
                                    budget,
                                );
                                let next_revision = self.revision.saturating_add(1);
                                let (outcome, limit_aborted) = self.commit_ready_checked(
                                    program_snapshot,
                                    working_queries,
                                    working_mutations,
                                    working,
                                    next_request_id,
                                    effects,
                                    events,
                                    diagnostics,
                                    next_revision,
                                    true,
                                    budget,
                                );
                                if !limit_aborted {
                                    self.suspended = Some(SuspendedPlan {
                                        remaining: steps[index + 1..].to_vec(),
                                        request_id,
                                        location: location.clone(),
                                    });
                                }
                                return PlanRunOutcome::Committed(outcome);
                            }
                            MutationStart::Failed {
                                diagnostics: start_diagnostics,
                            } => {
                                // A missing tool or other pre-dispatch failure
                                // stops the plan immediately: no request id is
                                // pending, no later step runs, and the failure
                                // is committed as its own revision.
                                diagnostics.extend(start_diagnostics);
                                let seed =
                                    self.eval_seed(&working, &working_queries, &working_mutations);
                                let program_snapshot = parse_program(
                                    &self.library,
                                    &self.config,
                                    &self.source,
                                    &seed,
                                    budget,
                                );
                                let next_revision = self.revision.saturating_add(1);
                                return PlanRunOutcome::Committed(self.commit_ready(
                                    program_snapshot,
                                    working_queries,
                                    working_mutations,
                                    working,
                                    next_request_id,
                                    effects,
                                    events,
                                    diagnostics,
                                    next_revision,
                                    budget,
                                ));
                            }
                        }
                    }
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticSource::Runtime,
                            codes::RUNTIME_ERROR,
                            format!("unknown run target \"{target}\""),
                        )
                        .with_statement_id(target.clone()),
                    );
                    let seed = self.eval_seed(&working, &working_queries, &working_mutations);
                    let program_snapshot =
                        parse_program(&self.library, &self.config, &self.source, &seed, budget);
                    let next_revision = self.revision.saturating_add(1);
                    return PlanRunOutcome::Committed(self.commit_ready(
                        program_snapshot,
                        working_queries,
                        working_mutations,
                        working,
                        next_request_id,
                        effects,
                        events,
                        diagnostics,
                        next_revision,
                        budget,
                    ));
                }
                ActionStep::ContinueConversation { message, context } => {
                    let (form_name, form_state) = match self.event_context(
                        location,
                        form_path.as_ref(),
                        &working,
                        &working_queries,
                        &working_mutations,
                        budget,
                    ) {
                        Ok(context) => context,
                        Err(event_diagnostics) => {
                            if resuming {
                                diagnostics.extend(event_diagnostics);
                                return self.action_limit_abort(diagnostics, location);
                            }
                            let next_revision = self.revision.saturating_add(1);
                            return PlanRunOutcome::Committed(
                                self.commit_query_limit_abort(event_diagnostics, next_revision),
                            );
                        }
                    };
                    events.push(HostEvent::new(
                        HostEventKind::ContinueConversation {
                            message: message.clone(),
                            context: context.clone(),
                        },
                        form_name,
                        form_state,
                    ));
                }
                ActionStep::OpenUrl { url } => {
                    let (form_name, form_state) = match self.event_context(
                        location,
                        form_path.as_ref(),
                        &working,
                        &working_queries,
                        &working_mutations,
                        budget,
                    ) {
                        Ok(context) => context,
                        Err(event_diagnostics) => {
                            if resuming {
                                diagnostics.extend(event_diagnostics);
                                return self.action_limit_abort(diagnostics, location);
                            }
                            let next_revision = self.revision.saturating_add(1);
                            return PlanRunOutcome::Committed(
                                self.commit_query_limit_abort(event_diagnostics, next_revision),
                            );
                        }
                    };
                    events.push(HostEvent::new(
                        HostEventKind::OpenUrl { url: url.clone() },
                        form_name,
                        form_state,
                    ));
                }
                ActionStep::CustomAction { name, params } => {
                    let (form_name, form_state) = match self.event_context(
                        location,
                        form_path.as_ref(),
                        &working,
                        &working_queries,
                        &working_mutations,
                        budget,
                    ) {
                        Ok(context) => context,
                        Err(event_diagnostics) => {
                            if resuming {
                                diagnostics.extend(event_diagnostics);
                                return self.action_limit_abort(diagnostics, location);
                            }
                            let next_revision = self.revision.saturating_add(1);
                            return PlanRunOutcome::Committed(
                                self.commit_query_limit_abort(event_diagnostics, next_revision),
                            );
                        }
                    };
                    events.push(HostEvent::new(
                        HostEventKind::CustomAction {
                            name: name.clone(),
                            params: params.clone(),
                        },
                        form_name,
                        form_state,
                    ));
                }
            }
        }
        let seed = self.eval_seed(&working, &working_queries, &working_mutations);
        let program = parse_program(&self.library, &self.config, &self.source, &seed, budget);
        let next_revision = self.revision.saturating_add(1);
        PlanRunOutcome::Committed(self.commit_ready(
            program,
            working_queries,
            working_mutations,
            working,
            next_request_id,
            effects,
            events,
            diagnostics,
            next_revision,
            budget,
        ))
    }

    fn action_limit_abort(
        &self,
        diagnostics: Vec<Diagnostic>,
        component_path: &InstancePath,
    ) -> PlanRunOutcome {
        let diagnostics = if diagnostics.is_empty() {
            vec![
                Diagnostic::new(
                    DiagnosticSource::Runtime,
                    codes::LIMIT_EXCEEDED,
                    "action evaluation exceeds step limit",
                )
                .with_path(component_path.as_str()),
            ]
        } else {
            diagnostics
        };
        PlanRunOutcome::Aborted(RuntimeOutcome {
            effects: Vec::new(),
            events: Vec::new(),
            diagnostics,
            mode: self.mode,
            revision: self.revision,
        })
    }

    /// Current immutable snapshot.
    pub fn snapshot(&self) -> &RuntimeSnapshot {
        &self.snapshot
    }

    /// Opaque serializable host-persisted state for the current revision.
    pub fn persisted_state(&self) -> PersistedMessageState {
        self.persisted.clone()
    }

    /// Current raw source text held by the session.
    pub fn source(&self) -> &str {
        &self.source
    }

    fn noop(&self, diagnostic: Diagnostic) -> RuntimeOutcome {
        RuntimeOutcome {
            effects: Vec::new(),
            events: Vec::new(),
            diagnostics: vec![diagnostic],
            mode: self.mode,
            revision: self.revision,
        }
    }

    fn eval_seed(
        &self,
        persisted: &PersistedMessageState,
        queries: &QueryRuntime,
        mutations: &MutationRuntime,
    ) -> EvalState {
        let mut seed = persisted.eval_state();
        seed.query_results = queries.latest_results();
        seed.mutation_results = mutations.latest_results();
        seed
    }

    /// Projects the form name and state snapshot for one host event from the
    /// evaluated tree as of the current action step, so earlier writes in the
    /// same plan are reflected in conditional fields, bindings, and values.
    fn event_context(
        &self,
        location: &InstancePath,
        form_path: Option<&InstancePath>,
        working: &PersistedMessageState,
        working_queries: &QueryRuntime,
        working_mutations: &MutationRuntime,
        budget: &mut EvalBudget,
    ) -> Result<(Option<String>, Object), Vec<Diagnostic>> {
        let seed = self.eval_seed(working, working_queries, working_mutations);
        let program = parse_program(&self.library, &self.config, &self.source, &seed, budget);
        if program.eval_step_limit_exceeded() {
            return Err(program.diagnostics().to_vec());
        }
        let analysis = Analysis::new(program.evaluated_tree(), &self.config.profile);
        let form_index = form_path.and_then(|path| {
            analysis
                .form_index(path)
                .or_else(|| analysis.nearest_form_for(location))
        });
        Ok(match form_index {
            Some(index) => (
                analysis.forms[index].name.clone(),
                analysis.form_event_state(index, working),
            ),
            None => (None, analysis.page_event_state(working)),
        })
    }

    fn commit_streaming(&mut self, program: ProgramSnapshot) -> RuntimeOutcome {
        let previous_diagnostics = self.snapshot.diagnostics().to_vec();
        self.runtime_program = program.runtime_program().clone();
        self.persisted = PersistedMessageState::default();
        self.persisted
            .update_from_evaluated(program.state_defaults());
        self.revision = self.revision.saturating_add(1);
        self.mode = RuntimeMode::Streaming;
        let snapshot = commit_snapshot(
            &self.config,
            &program,
            &self.persisted,
            &self.queries,
            &self.mutations,
            &[],
            &[],
            Vec::new(),
            RuntimeMode::Streaming,
            self.revision,
        );
        let delta = diagnostic_delta(&previous_diagnostics, snapshot.diagnostics());
        self.snapshot = snapshot;
        RuntimeOutcome {
            effects: Vec::new(),
            events: Vec::new(),
            diagnostics: delta,
            mode: RuntimeMode::Streaming,
            revision: self.revision,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_ready(
        &mut self,
        program: ProgramSnapshot,
        queries: QueryRuntime,
        mutations: MutationRuntime,
        persisted: PersistedMessageState,
        next_request_id: u64,
        effects: Vec<HostEffect>,
        events: Vec<HostEvent>,
        extra_diagnostics: Vec<Diagnostic>,
        revision: u64,
        budget: &mut EvalBudget,
    ) -> RuntimeOutcome {
        self.commit_ready_checked(
            program,
            queries,
            mutations,
            persisted,
            next_request_id,
            effects,
            events,
            extra_diagnostics,
            revision,
            true,
            budget,
        )
        .0
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_ready_without_query_sync(
        &mut self,
        program: ProgramSnapshot,
        queries: QueryRuntime,
        mutations: MutationRuntime,
        persisted: PersistedMessageState,
        next_request_id: u64,
        effects: Vec<HostEffect>,
        events: Vec<HostEvent>,
        extra_diagnostics: Vec<Diagnostic>,
        revision: u64,
        budget: &mut EvalBudget,
    ) -> RuntimeOutcome {
        self.commit_ready_checked(
            program,
            queries,
            mutations,
            persisted,
            next_request_id,
            effects,
            events,
            extra_diagnostics,
            revision,
            false,
            budget,
        )
        .0
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_ready_checked(
        &mut self,
        program: ProgramSnapshot,
        mut queries: QueryRuntime,
        mut mutations: MutationRuntime,
        mut persisted: PersistedMessageState,
        next_request_id: u64,
        mut effects: Vec<HostEffect>,
        events: Vec<HostEvent>,
        extra_diagnostics: Vec<Diagnostic>,
        revision: u64,
        synchronize_queries: bool,
        budget: &mut EvalBudget,
    ) -> (RuntimeOutcome, bool) {
        if program.eval_step_limit_exceeded() {
            let diagnostics = program.diagnostics().to_vec();
            return (self.commit_query_limit_abort(diagnostics, revision), true);
        }
        let previous_diagnostics = self.snapshot.diagnostics().to_vec();
        let runtime_program = program.runtime_program().clone();
        persisted.update_from_evaluated(program.state_defaults());
        mutations.synchronize(runtime_program.mutations());
        let mutation_results = mutations.latest_results();
        if synchronize_queries {
            let definitions: Vec<QueryStatement> = runtime_program.queries().to_vec();
            let query_sync = queries.synchronize(
                &definitions,
                &runtime_program,
                &self.library,
                &self.config,
                &mut persisted,
                &mutation_results,
                budget,
            );
            if let Some(diagnostics) = query_sync.limit_abort {
                return (self.commit_query_limit_abort(diagnostics, revision), true);
            }
            effects.extend(query_sync.effects);
        }
        let (query_statuses, query_status_diagnostics) = match evaluate_query_statuses(
            &self.library,
            &self.config,
            &runtime_program,
            &mut persisted,
            &queries,
            &mutations,
            budget,
        ) {
            Ok(result) => result,
            Err(diagnostics) => {
                return (self.commit_query_limit_abort(diagnostics, revision), true);
            }
        };
        self.persisted = persisted;
        self.next_request_id = next_request_id;
        self.runtime_program = runtime_program;
        self.queries = queries;
        self.mutations = mutations;
        self.revision = revision;
        self.mode = RuntimeMode::Ready;
        let snapshot = commit_snapshot(
            &self.config,
            &program,
            &self.persisted,
            &self.queries,
            &self.mutations,
            &extra_diagnostics,
            &query_status_diagnostics,
            query_statuses,
            RuntimeMode::Ready,
            self.revision,
        );
        let mut diagnostics = diagnostic_delta(&previous_diagnostics, snapshot.diagnostics());
        for diagnostic in extra_diagnostics {
            if !diagnostics.contains(&diagnostic) {
                diagnostics.push(diagnostic);
            }
        }
        self.snapshot = snapshot;
        (
            RuntimeOutcome {
                effects,
                events,
                diagnostics,
                mode: RuntimeMode::Ready,
                revision: self.revision,
            },
            false,
        )
    }

    fn commit_query_limit_abort(
        &mut self,
        diagnostics: Vec<Diagnostic>,
        revision: u64,
    ) -> RuntimeOutcome {
        let previous_diagnostics = self.snapshot.diagnostics().to_vec();
        self.runtime_program = Arc::new(RuntimeProgram::default());
        // The aborted revision's working runtime may have allocated query
        // request sequences, but its effects were suppressed, so only the
        // previously committed high-watermark survives the reset.
        self.queries = self.queries.reset_preserving_sequences();
        self.mutations = MutationRuntime::new();
        // Resetting the mutation runtime drops its pending requests, so any
        // suspended plan referencing one is orphaned and must be cleared too.
        self.suspended = None;
        self.revision = revision;
        self.mode = RuntimeMode::Ready;
        let state = self.persisted.state().clone();
        let snapshot = RuntimeSnapshot::new(
            EvaluatedTree::default(),
            state.clone(),
            state,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            order_diagnostics(diagnostics),
            RuntimeMode::Ready,
            revision,
        );
        let outcome_diagnostics = diagnostic_delta(&previous_diagnostics, snapshot.diagnostics());
        self.snapshot = snapshot;
        RuntimeOutcome {
            effects: Vec::new(),
            events: Vec::new(),
            diagnostics: outcome_diagnostics,
            mode: RuntimeMode::Ready,
            revision: self.revision,
        }
    }
}

fn empty_snapshot(mode: RuntimeMode, revision: u64) -> RuntimeSnapshot {
    RuntimeSnapshot::new(
        EvaluatedTree::default(),
        Object::new(),
        Object::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        mode,
        revision,
    )
}

#[allow(clippy::too_many_arguments)]
fn evaluate_query_statuses(
    library: &ValidatedLibrary,
    config: &RuntimeConfig,
    runtime_program: &RuntimeProgram,
    persisted: &mut PersistedMessageState,
    queries: &QueryRuntime,
    mutations: &MutationRuntime,
    budget: &mut EvalBudget,
) -> Result<(Vec<QueryStatus>, Vec<Diagnostic>), Vec<Diagnostic>> {
    let mut base_seed = persisted.eval_state();
    base_seed.query_results = queries.latest_results();
    base_seed.mutation_results = mutations.latest_results();
    let mut query_statuses = Vec::with_capacity(queries.states().len());
    let mut evaluation_diagnostics = Vec::new();
    for state in queries.states() {
        let evaluation = runtime_program.evaluate_query_defaults(
            state.definition(),
            &base_seed,
            library,
            &config.custom_functions,
            &config.limits,
            budget,
        );
        if evaluation.limit_exceeded {
            return Err(query_limit_diagnostics(
                state.definition().name(),
                evaluation.diagnostics,
            ));
        }
        for diagnostic in &evaluation.diagnostics {
            if !evaluation_diagnostics.contains(diagnostic) {
                evaluation_diagnostics.push(diagnostic.clone());
            }
        }
        persisted.merge_from_eval_state(&evaluation.state);
        base_seed = evaluation.state;
        let defaults = evaluation.value;
        let data = state.latest().cloned().unwrap_or_else(|| defaults.clone());
        query_statuses.push(QueryStatus::new(
            state.definition().name().to_owned(),
            state.tool_name().map(str::to_owned),
            state.is_loading(),
            state.is_refetching(),
            state.errors().to_vec(),
            data,
            state.latest().cloned(),
            defaults,
            state.generation(),
        ));
    }
    Ok((query_statuses, evaluation_diagnostics))
}

#[allow(clippy::too_many_arguments)]
fn commit_snapshot(
    config: &RuntimeConfig,
    program: &ProgramSnapshot,
    persisted: &PersistedMessageState,
    queries: &QueryRuntime,
    mutations: &MutationRuntime,
    extra_diagnostics: &[Diagnostic],
    status_diagnostics: &[Diagnostic],
    query_statuses: Vec<QueryStatus>,
    mode: RuntimeMode,
    revision: u64,
) -> RuntimeSnapshot {
    let analysis = Analysis::new(program.evaluated_tree(), &config.profile);
    let field_values = analysis.field_values(persisted);
    let forms = analysis.form_specs();
    let field_issues = analysis.field_issues(persisted, &config.limits);
    let mutation_statuses: Vec<_> = mutations
        .states()
        .iter()
        .map(|state| state.status_view())
        .collect();
    let mut diagnostics = program.diagnostics().to_vec();
    for state in queries.states() {
        diagnostics.extend(state.errors().iter().cloned());
        for diagnostic in state.evaluation_diagnostics() {
            if !diagnostics.contains(diagnostic) {
                diagnostics.push(diagnostic.clone());
            }
        }
    }
    for state in mutations.states() {
        diagnostics.extend(state.diagnostics().iter().cloned());
        for diagnostic in state.evaluation_diagnostics() {
            if !diagnostics.contains(diagnostic) {
                diagnostics.push(diagnostic.clone());
            }
        }
    }
    for diagnostic in status_diagnostics {
        if !diagnostics.contains(diagnostic) {
            diagnostics.push(diagnostic.clone());
        }
    }
    for diagnostic in extra_diagnostics {
        if !diagnostics.contains(diagnostic) {
            diagnostics.push(diagnostic.clone());
        }
    }
    let diagnostics = order_diagnostics(diagnostics);
    let mut state_defaults = program.state_defaults().clone();
    for (name, value) in persisted.state() {
        if !state_defaults.contains_key(name) {
            state_defaults.insert(name.to_owned(), value.clone());
        }
    }
    RuntimeSnapshot::new(
        program.evaluated_tree().clone(),
        persisted.state().clone(),
        state_defaults,
        field_values,
        forms,
        field_issues,
        query_statuses,
        mutation_statuses,
        diagnostics,
        mode,
        revision,
    )
}

fn validation_failed_diagnostic(form: &FormEntry, issues: &[ValidationIssue]) -> Diagnostic {
    let failing = issues
        .iter()
        .map(ValidationIssue::field)
        .collect::<Vec<_>>()
        .join(", ");
    let message = match &form.name {
        Some(name) => format!("form \"{name}\" failed validation"),
        None => format!("form \"{}\" failed validation", form.instance_path),
    };
    Diagnostic::new(DiagnosticSource::Runtime, codes::VALIDATION_FAILED, message)
        .with_path(form.instance_path.as_str())
        .with_hint(format!("invalid fields: {failing}"))
}

fn parse_program(
    library: &ValidatedLibrary,
    config: &RuntimeConfig,
    source: &str,
    state: &EvalState,
    budget: &mut EvalBudget,
) -> ProgramSnapshot {
    parse_with_state_and_limits_and_budget(
        source,
        library,
        &config.custom_functions,
        &config.limits,
        state,
        budget,
    )
}

fn order_diagnostics(diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut parser = Vec::new();
    let mut runtime = Vec::new();
    let mut query = Vec::new();
    let mut mutation = Vec::new();
    for diagnostic in diagnostics {
        match diagnostic.source() {
            DiagnosticSource::Parser => parser.push(diagnostic),
            DiagnosticSource::Runtime => runtime.push(diagnostic),
            DiagnosticSource::Query => query.push(diagnostic),
            DiagnosticSource::Mutation => mutation.push(diagnostic),
        }
    }
    // Parser diagnostics arrive in statement/source order and runtime
    // diagnostics in evaluation order, both already tie-broken by path then
    // code by program analysis. Query and mutation diagnostics come from
    // per-statement state lists, so order them deterministically by path then
    // code within each source stage.
    query.sort_by(diagnostic_path_and_code_order);
    mutation.sort_by(diagnostic_path_and_code_order);
    let mut ordered =
        Vec::with_capacity(parser.len() + runtime.len() + query.len() + mutation.len());
    ordered.extend(parser);
    ordered.extend(runtime);
    ordered.extend(query);
    ordered.extend(mutation);
    ordered
}

fn diagnostic_path_and_code_order(left: &Diagnostic, right: &Diagnostic) -> std::cmp::Ordering {
    left.path()
        .unwrap_or("")
        .cmp(right.path().unwrap_or(""))
        .then_with(|| left.code().cmp(right.code()))
}

fn diagnostic_delta(previous: &[Diagnostic], current: &[Diagnostic]) -> Vec<Diagnostic> {
    let mut remaining: Vec<&Diagnostic> = previous.iter().collect();
    let mut delta = Vec::new();
    for diagnostic in current {
        if let Some(index) = remaining.iter().position(|earlier| *earlier == diagnostic) {
            remaining.remove(index);
        } else {
            delta.push(diagnostic.clone());
        }
    }
    delta
}

fn field_name<'a>(
    component: &'a ComponentInstance,
    descriptor: &FieldComponentProfile,
) -> Option<&'a str> {
    match component.prop(descriptor.name_prop()) {
        Some(Node::Value(Value::String(name))) => Some(name.as_str()),
        _ => None,
    }
}

fn find_component<'a>(
    node: Option<&'a Node>,
    target: &InstancePath,
) -> Option<&'a ComponentInstance> {
    match node? {
        Node::Component(component) => {
            if component.path() == target {
                return Some(component);
            }
            for prop in component.props() {
                if let Some(found) = find_component(Some(prop.value()), target) {
                    return Some(found);
                }
            }
            None
        }
        Node::Array(items) => items
            .iter()
            .find_map(|item| find_component(Some(item), target)),
        Node::Object(entries) => entries
            .iter()
            .find_map(|(_, value)| find_component(Some(value), target)),
        Node::Action(action) => action.calls().iter().find_map(|call| {
            call.args()
                .iter()
                .find_map(|argument| find_component(Some(argument), target))
        }),
        Node::Value(_) | Node::Binding(_) => None,
    }
}
