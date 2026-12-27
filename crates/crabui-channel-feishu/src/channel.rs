//! Host-facing Feishu channel, sessions, records, and render results.

use crabui::diagnostics::codes;
use crabui::{
    Command, ConfigError, CustomFunctions, Diagnostic, DiagnosticSource, FormSpec, HostEffect,
    HostEvent, InstancePath, Limits, PersistedMessageState, Runtime, RuntimeConfig, RuntimeMode,
    RuntimeSnapshot, ToolCatalog, Value,
};

use serde::{Deserialize, Serialize};

use crate::card::FeishuCard;
use crate::profile::feishu_profile;
use crate::{feishu_library, render::render_snapshot};

/// Host configuration for [`FeishuChannel`].
///
/// The default configuration is neutral: an empty tool catalog, no custom
/// functions, and default [`Limits`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct FeishuConfig {
    /// Ordered, case-sensitive host tool catalog.
    pub tools: ToolCatalog,
    /// Synchronous host-supplied custom functions.
    pub custom_functions: CustomFunctions,
    /// Safety limits applied to parsing and runtime revisions.
    pub limits: Limits,
}

fn malformed(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(DiagnosticSource::Runtime, codes::RUNTIME_ERROR, message)
}

enum Routed {
    Command(Command),
    Malformed(Diagnostic),
}

/// The host-persisted state for one Feishu message.
///
/// A host stores only the message source and the opaque serializable runtime
/// state; live sessions stay in memory in the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageRecord {
    /// Current OpenUI Lang message source.
    pub source: String,
    /// Opaque serializable persisted runtime state.
    pub state: PersistedMessageState,
}

impl MessageRecord {
    /// Creates a record from `source` with default persisted state.
    pub fn new(source: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            state: PersistedMessageState::default(),
        }
    }
}

/// Normalized Feishu card callback interaction.
///
/// At most one of `value` and `patch` may be present: a present `patch`
/// submits a form, a present `value` changes a field, and an action id alone
/// triggers a component action.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Interaction {
    /// Full [`InstancePath`](crabui::InstancePath) string of the target.
    pub action_id: Option<String>,
    /// Normalized field value for a field change.
    pub value: Option<Value>,
    /// Field-name keyed form patch for a form submission.
    pub patch: Option<crabui::Object>,
}

/// Result of opening or updating a Feishu session.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RenderResult {
    /// Compiled Feishu Card JSON 2.0 document.
    pub card: FeishuCard,
    /// Updated message record to persist.
    pub record: MessageRecord,
    /// Host effects produced by this revision.
    pub effects: Vec<HostEffect>,
    /// Host events produced by this revision.
    pub events: Vec<HostEvent>,
    /// Full snapshot diagnostics plus any one-shot channel diagnostic.
    pub diagnostics: Vec<Diagnostic>,
    /// Form descriptors for the current snapshot.
    pub forms: Vec<FormSpec>,
}

/// The Feishu channel: fixed library/profile runtime and session factory.
#[derive(Debug, Clone)]
pub struct FeishuChannel {
    runtime: Runtime,
}

impl FeishuChannel {
    /// Constructs a channel from `config`, validating the fixed Feishu library
    /// and runtime profile.
    pub fn new(config: FeishuConfig) -> Result<Self, ConfigError> {
        let library = feishu_library()
            .validate()
            .expect("the fixed Feishu library must validate");
        let runtime_config = RuntimeConfig::default()
            .with_profile(feishu_profile())
            .with_tools(config.tools)
            .with_custom_functions(config.custom_functions)
            .with_limits(config.limits);
        let runtime = Runtime::new(library, runtime_config)?;
        Ok(Self { runtime })
    }

    /// Opens a new session in Streaming mode with its initial render result.
    pub fn open_streaming(&self) -> (FeishuSession, RenderResult) {
        let (session, outcome) = self.runtime.streaming();
        let session = FeishuSession { session };
        let result = session.render_outcome(outcome);
        (session, result)
    }

    /// Opens a new Ready session from `record`, reissuing queries.
    pub fn open_ready(&self, record: &MessageRecord) -> (FeishuSession, RenderResult) {
        let (session, outcome) = self.runtime.ready(&record.source, record.state.clone());
        let session = FeishuSession { session };
        let result = session.render_outcome(outcome);
        (session, result)
    }
}

/// A live per-message Feishu session.
#[derive(Debug)]
pub struct FeishuSession {
    session: crabui::Session,
}

impl FeishuSession {
    /// Appends one streaming chunk and renders the Streaming snapshot.
    pub fn push_source(&mut self, chunk: &str) -> RenderResult {
        let outcome = self.session.push_source(chunk);
        self.render_outcome(outcome)
    }

    /// Promotes a Streaming session to Ready, starts queries, and renders.
    pub fn finish_source(&mut self) -> RenderResult {
        let outcome = self.session.finish_source();
        self.render_outcome(outcome)
    }

    /// Replaces the full Ready source and renders while preserving state.
    pub fn replace_source(&mut self, source: &str) -> RenderResult {
        let outcome = self.session.replace_source(source);
        self.render_outcome(outcome)
    }

    /// Applies one normalized interaction and renders the updated snapshot.
    ///
    /// A present `patch` routes to `SubmitForm` (the action id must resolve to
    /// a served form instance path), a present `value` routes to `FieldChange`,
    /// and an action id alone routes to `TriggerAction`. In Streaming mode,
    /// malformed interactions (both value and patch, missing or unparseable
    /// action id or form path, or a missing field value), and unresolved form
    /// paths leave the snapshot and record unchanged and return the current
    /// card with a one-shot `runtime-error` diagnostic that is never stored in
    /// the snapshot or record. Parseable unknown targets are delegated to the
    /// core runtime's diagnostic no-op.
    pub fn apply_interaction(&mut self, interaction: Interaction) -> RenderResult {
        if self.session.snapshot().mode() != RuntimeMode::Ready {
            return self
                .render_static(vec![malformed("interactions are only valid in Ready mode")]);
        }
        match self.route_interaction(interaction) {
            Routed::Command(command) => {
                let outcome = self.session.dispatch(command);
                self.render_outcome(outcome)
            }
            Routed::Malformed(diagnostic) => self.render_static(vec![diagnostic]),
        }
    }

    /// Applies a button/action-only interaction by `action_id`.
    ///
    /// Thin sugar for [`FeishuSession::apply_interaction`] with a present
    /// `action_id` and neither `value` nor `patch`.
    pub fn apply_action(&mut self, action_id: &str) -> RenderResult {
        self.apply_interaction(Interaction {
            action_id: Some(action_id.to_owned()),
            value: None,
            patch: None,
        })
    }

    /// Submits a form patch keyed by field names to `form_id`.
    ///
    /// Thin sugar for [`FeishuSession::apply_interaction`] with a present
    /// `action_id` and `patch`.
    pub fn submit_form(&mut self, form_id: &str, patch: crate::Object) -> RenderResult {
        self.apply_interaction(Interaction {
            action_id: Some(form_id.to_owned()),
            value: None,
            patch: Some(patch),
        })
    }

    /// Dispatches a typed host command and renders the updated snapshot.
    ///
    /// Forwards commands such as `ResolveTool` and `Refresh` to the core
    /// session and returns the rendered snapshot with updated record, effects,
    /// events, diagnostics, and forms. In Streaming mode, commands are rejected
    /// as a diagnostic no-op without side effects.
    pub fn dispatch_command(&mut self, command: Command) -> RenderResult {
        let outcome = self.session.dispatch(command);
        self.render_outcome(outcome)
    }

    fn route_interaction(&self, interaction: Interaction) -> Routed {
        let Interaction {
            action_id,
            value,
            patch,
        } = interaction;
        if value.is_some() && patch.is_some() {
            return Routed::Malformed(malformed(
                "interaction cannot carry both a value and a patch",
            ));
        }
        let Some(action_id) = action_id else {
            return Routed::Malformed(malformed("interaction requires an action id"));
        };
        let Ok(path) = action_id.parse::<InstancePath>() else {
            return Routed::Malformed(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::RUNTIME_ERROR,
                format!("invalid action id \"{action_id}\""),
            ));
        };
        if let Some(patch) = patch {
            if self.session.snapshot().form(&path).is_none() {
                return Routed::Malformed(
                    Diagnostic::new(
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!("unknown form instance \"{action_id}\""),
                    )
                    .with_path(action_id),
                );
            }
            Routed::Command(Command::SubmitForm { form: path, patch })
        } else if let Some(value) = value {
            Routed::Command(Command::FieldChange {
                target: path,
                value,
            })
        } else if self
            .session
            .snapshot()
            .field_values()
            .iter()
            .any(|field| field.instance_path() == &path)
        {
            Routed::Malformed(
                Diagnostic::new(
                    DiagnosticSource::Runtime,
                    codes::RUNTIME_ERROR,
                    format!("field interaction \"{action_id}\" requires a value"),
                )
                .with_path(action_id),
            )
        } else {
            Routed::Command(Command::TriggerAction { component: path })
        }
    }

    /// Current immutable runtime snapshot.
    pub fn snapshot(&self) -> &RuntimeSnapshot {
        self.session.snapshot()
    }

    /// Current message record carrying the source and persisted state.
    pub fn record(&self) -> MessageRecord {
        MessageRecord {
            source: self.session.source().to_owned(),
            state: self.session.persisted_state(),
        }
    }

    fn render_static(&self, extra_diagnostics: Vec<Diagnostic>) -> RenderResult {
        let snapshot = self.session.snapshot();
        let mut rendered = render_snapshot(snapshot);
        let mut diagnostics = snapshot.diagnostics().to_vec();
        for diagnostic in rendered.diagnostics.drain(..) {
            if !diagnostics.contains(&diagnostic) {
                diagnostics.push(diagnostic);
            }
        }
        for diagnostic in extra_diagnostics {
            if !diagnostics.contains(&diagnostic) {
                diagnostics.push(diagnostic);
            }
        }
        RenderResult {
            card: rendered.card,
            record: self.record(),
            effects: Vec::new(),
            events: Vec::new(),
            diagnostics,
            forms: snapshot.forms().to_vec(),
        }
    }

    fn render_outcome(&self, outcome: crabui::RuntimeOutcome) -> RenderResult {
        let snapshot = self.session.snapshot();
        let mut rendered = render_snapshot(snapshot);
        let mut diagnostics = snapshot.diagnostics().to_vec();
        for diagnostic in outcome.diagnostics {
            if !diagnostics.contains(&diagnostic) {
                diagnostics.push(diagnostic);
            }
        }
        for diagnostic in rendered.diagnostics.drain(..) {
            if !diagnostics.contains(&diagnostic) {
                diagnostics.push(diagnostic);
            }
        }
        let streaming = snapshot.mode() == RuntimeMode::Streaming;
        RenderResult {
            card: rendered.card,
            record: self.record(),
            effects: if streaming {
                Vec::new()
            } else {
                outcome.effects
            },
            events: if streaming {
                Vec::new()
            } else {
                outcome.events
            },
            diagnostics,
            forms: snapshot.forms().to_vec(),
        }
    }
}
