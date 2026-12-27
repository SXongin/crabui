//! Per-message runtime sessions and revision transitions.

use std::sync::Arc;

use crate::diagnostics::{Diagnostic, DiagnosticSource, codes};
use crate::effects::{Command, HostEvent, HostEventKind};
use crate::library::ValidatedLibrary;
use crate::parser::{
    ActionPlan, ActionStep, ComponentInstance, EvalState, EvaluatedTree, InstancePath, Node,
    ProgramSnapshot, RuntimeProgram, StreamParser, merge_statements_with_options,
    parse_with_state_and_limits,
};
use crate::value::{Object, Value};

use super::RuntimeMode;
use super::config::RuntimeConfig;
use super::forms::{Analysis, FormEntry, ValidationIssue};
use super::persisted::PersistedMessageState;
use super::profile::FieldComponentProfile;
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
        let snapshot = RuntimeSnapshot::new(
            EvaluatedTree::default(),
            Object::new(),
            Object::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            RuntimeMode::Streaming,
            0,
        );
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
        let program = parse_program(&library, &config, source, &seed);
        let runtime_program = program.runtime_program().clone();
        persisted.update_from_evaluated(program.state_defaults());
        let diagnostics = order_diagnostics(program.diagnostics().to_vec());
        let analysis = Analysis::new(program.evaluated_tree(), &config.profile);
        let field_values = analysis.field_values(&persisted);
        let forms = analysis.form_specs();
        let field_issues = analysis.field_issues(&persisted, &config.limits);
        let snapshot = RuntimeSnapshot::new(
            program.evaluated_tree().clone(),
            persisted.state().clone(),
            program.state_defaults().clone(),
            field_values,
            forms,
            field_issues,
            diagnostics.clone(),
            RuntimeMode::Ready,
            0,
        );
        let outcome = RuntimeOutcome {
            effects: Vec::new(),
            events: Vec::new(),
            diagnostics,
            mode: RuntimeMode::Ready,
            revision: 0,
        };
        let session = Self {
            library,
            config,
            mode: RuntimeMode::Ready,
            revision: 0,
            source: source.to_owned(),
            stream: None,
            snapshot,
            persisted,
            runtime_program,
        };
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
        self.commit(program, RuntimeMode::Streaming)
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
        let program = stream.finish();
        self.commit(program, RuntimeMode::Ready)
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
        let seed = self.persisted.eval_state();
        let program = parse_program(&self.library, &self.config, source, &seed);
        self.source = source.to_owned();
        self.commit(program, RuntimeMode::Ready)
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
        let seed = self.persisted.eval_state();
        let merged = merge_statements_with_options(
            &self.source,
            patch,
            &self.library,
            &self.config.limits,
            &self.config.custom_functions,
            &seed,
        );
        if !merged.is_fatal() {
            self.source = merged.merged_source().to_owned();
        }
        let program = merged.program().clone();
        self.commit(program, RuntimeMode::Ready)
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
            Command::ResolveTool { request_id, .. } => self.noop(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                format!("unknown tool request \"{request_id}\""),
            )),
        }
    }

    fn field_change(&mut self, target: InstancePath, value: Value) -> RuntimeOutcome {
        let scope_path = Analysis::new(self.snapshot.evaluated_tree(), &self.config.profile)
            .scope_path_for(&target);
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
            let Some(name) = field_name(component, descriptor) else {
                return self.noop(
                    Diagnostic::new(
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!("field instance \"{target}\" has no valid field name"),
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
            (name.to_owned(), binding)
        };
        let (name, binding) = resolved;
        self.persisted
            .set_field_value(&scope_path, &name, value.clone());
        if let Some(variable) = binding {
            self.persisted.write_state(&variable, value);
        }
        let seed = self.persisted.eval_state();
        let program = parse_program(&self.library, &self.config, &self.source, &seed);
        self.commit(program, RuntimeMode::Ready)
    }

    fn trigger_action(&mut self, component_path: InstancePath) -> RuntimeOutcome {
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
            }
            wrote_field = true;
        }
        let issues = analysis.validate_form(form_index, &working, &self.config.limits);
        if !issues.is_empty() {
            let diagnostic = validation_failed_diagnostic(&analysis.forms[form_index], &issues);
            if wrote_field {
                self.persisted = working;
                let seed = self.persisted.eval_state();
                let program = parse_program(&self.library, &self.config, &self.source, &seed);
                let mut outcome = self.commit(program, RuntimeMode::Ready);
                if !outcome.diagnostics.contains(&diagnostic) {
                    outcome.diagnostics.push(diagnostic);
                }
                return outcome;
            }
            return self.noop(diagnostic);
        }
        self.persisted = working;
        let plan = analysis.forms[form_index]
            .action_prop
            .as_deref()
            .and_then(|prop| self.runtime_program.action_plan(form_path.as_str(), prop))
            .cloned();
        if let Some(plan) = plan {
            return self.execute_plan(
                &plan,
                &form_path,
                &analysis,
                Some(form_index),
                self.persisted.clone(),
            );
        }
        let seed = self.persisted.eval_state();
        let program = parse_program(&self.library, &self.config, &self.source, &seed);
        self.commit(program, RuntimeMode::Ready)
    }

    fn execute_plan(
        &mut self,
        plan: &ActionPlan,
        location: &InstancePath,
        analysis: &Analysis,
        form_index: Option<usize>,
        mut working: PersistedMessageState,
    ) -> RuntimeOutcome {
        let program = Arc::clone(&self.runtime_program);
        let mut events = Vec::new();
        let mut diagnostics = Vec::new();
        let event_context = |working: &PersistedMessageState| match form_index {
            Some(index) => (
                analysis.forms[index].name.clone(),
                analysis.form_event_state(index, working),
            ),
            None => (None, analysis.page_event_state(working)),
        };
        for step in &plan.steps {
            match step {
                ActionStep::Set(step) => {
                    let evaluation = program.evaluate_set(
                        step,
                        &working.eval_state(),
                        &self.library,
                        &self.config.custom_functions,
                        &self.config.limits,
                    );
                    diagnostics.extend(evaluation.diagnostics);
                    if evaluation.limit_exceeded {
                        return self.action_limit_abort(diagnostics, location);
                    }
                    working.replace_eval_state(&evaluation.state);
                    let value = evaluation.value;
                    working.write_state(step.target(), value.clone());
                    analysis.sync_bound_field_slots(&mut working, step.target(), &value);
                }
                ActionStep::Reset(step) => {
                    let evaluation = program.evaluate_reset(
                        step,
                        &working.eval_state(),
                        &self.library,
                        &self.config.custom_functions,
                        &self.config.limits,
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
                    let _ = target;
                }
                ActionStep::ContinueConversation { message, context } => {
                    let (form_name, form_state) = event_context(&working);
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
                    let (form_name, form_state) = event_context(&working);
                    events.push(HostEvent::new(
                        HostEventKind::OpenUrl { url: url.clone() },
                        form_name,
                        form_state,
                    ));
                }
                ActionStep::CustomAction { name, params } => {
                    let (form_name, form_state) = event_context(&working);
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
        self.persisted = working;
        let seed = self.persisted.eval_state();
        let program = parse_program(&self.library, &self.config, &self.source, &seed);
        let mut outcome = self.commit(program, RuntimeMode::Ready);
        outcome.events = events;
        for diagnostic in diagnostics {
            if !outcome.diagnostics.contains(&diagnostic) {
                outcome.diagnostics.push(diagnostic);
            }
        }
        outcome
    }

    fn action_limit_abort(
        &self,
        diagnostics: Vec<Diagnostic>,
        component_path: &InstancePath,
    ) -> RuntimeOutcome {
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
        RuntimeOutcome {
            effects: Vec::new(),
            events: Vec::new(),
            diagnostics,
            mode: self.mode,
            revision: self.revision,
        }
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

    fn commit(&mut self, program: ProgramSnapshot, mode: RuntimeMode) -> RuntimeOutcome {
        let previous_diagnostics = self.snapshot.diagnostics().to_vec();
        self.runtime_program = program.runtime_program().clone();
        self.persisted
            .update_from_evaluated(program.state_defaults());
        self.revision = self.revision.saturating_add(1);
        let diagnostics = order_diagnostics(program.diagnostics().to_vec());
        let delta = diagnostic_delta(&previous_diagnostics, &diagnostics);
        self.mode = mode;
        let analysis = Analysis::new(program.evaluated_tree(), &self.config.profile);
        let field_values = analysis.field_values(&self.persisted);
        let forms = analysis.form_specs();
        let field_issues = analysis.field_issues(&self.persisted, &self.config.limits);
        self.snapshot = RuntimeSnapshot::new(
            program.evaluated_tree().clone(),
            self.persisted.state().clone(),
            program.state_defaults().clone(),
            field_values,
            forms,
            field_issues,
            diagnostics,
            mode,
            self.revision,
        );
        RuntimeOutcome {
            effects: Vec::new(),
            events: Vec::new(),
            diagnostics: delta,
            mode,
            revision: self.revision,
        }
    }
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
) -> ProgramSnapshot {
    parse_with_state_and_limits(
        source,
        library,
        &config.custom_functions,
        &config.limits,
        state,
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
    let mut ordered =
        Vec::with_capacity(parser.len() + runtime.len() + query.len() + mutation.len());
    ordered.extend(parser);
    ordered.extend(runtime);
    ordered.extend(query);
    ordered.extend(mutation);
    ordered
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
