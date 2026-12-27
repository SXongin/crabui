//! Per-message runtime sessions and revision transitions.

use crate::diagnostics::{Diagnostic, DiagnosticSource, codes};
use crate::effects::Command;
use crate::library::ValidatedLibrary;
use crate::parser::{
    EvaluatedTree, EvalState, ProgramSnapshot, StreamParser, merge_statements_with_options,
    parse_with_state_and_limits,
};
use crate::value::Object;

use super::RuntimeMode;
use super::config::RuntimeConfig;
use super::persisted::PersistedMessageState;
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
        persisted.update_from_evaluated(program.state_defaults());
        let diagnostics = order_diagnostics(program.diagnostics().to_vec());
        let snapshot = RuntimeSnapshot::new(
            program.evaluated_tree().clone(),
            persisted.state().clone(),
            program.state_defaults().clone(),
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
        let diagnostic = match command {
            Command::FieldChange { target, .. } => Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                format!("unknown field instance \"{target}\""),
            )
            .with_path(target.as_str()),
            Command::TriggerAction { component } => Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                format!("unknown action instance \"{component}\""),
            )
            .with_path(component.as_str()),
            Command::SubmitForm { form, .. } => Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                format!("unknown form instance \"{form}\""),
            )
            .with_path(form.as_str()),
            Command::ResolveTool { request_id, .. } => Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                format!("unknown tool request \"{request_id}\""),
            ),
        };
        self.noop(diagnostic)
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
        self.persisted
            .update_from_evaluated(program.state_defaults());
        self.revision = self.revision.saturating_add(1);
        let diagnostics = order_diagnostics(program.diagnostics().to_vec());
        let delta = diagnostic_delta(&previous_diagnostics, &diagnostics);
        self.mode = mode;
        self.snapshot = RuntimeSnapshot::new(
            program.evaluated_tree().clone(),
            self.persisted.state().clone(),
            program.state_defaults().clone(),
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
