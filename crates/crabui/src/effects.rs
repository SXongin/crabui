//! Host-facing runtime effects, events, tool requests, and session commands.
//!
//! A runtime revision produces [`HostEffect`] values requesting tool calls or
//! refresh schedules and [`HostEvent`] values reporting structured actions the
//! host delivers. The host executes tools and returns results through
//! [`Command::ResolveTool`], which names a live [`RequestId`] previously
//! emitted in a [`ToolRequest`]. The runtime owns no transport, timers, or
//! storage; these types are the deterministic contract between a host and a
//! [`Session`](crate::runtime::Session).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::parser::InstancePath;
use crate::value::{Object, Value};

/// Ordered, case-sensitive list of tool names supplied by the host.
///
/// The catalog drives synchronous tool resolution and `tool-not-found` hints.
/// Names are compared case-sensitively and iteration order matches insertion
/// order; insert of an existing name is a no-op.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolCatalog {
    names: Vec<String>,
}

impl ToolCatalog {
    /// Creates an empty tool catalog.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts `name` when absent, returning `true` if it was added.
    pub fn insert(&mut self, name: impl Into<String>) -> bool {
        let name = name.into();
        if self.names.iter().any(|existing| existing == &name) {
            return false;
        }
        self.names.push(name);
        true
    }

    /// Appends `name` when absent, ignoring duplicates.
    pub fn push(&mut self, name: impl Into<String>) {
        self.insert(name);
    }

    /// Returns `true` when `name` is present with exact case.
    pub fn contains(&self, name: &str) -> bool {
        self.names.iter().any(|existing| existing == name)
    }

    /// Number of tool names in the catalog.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Returns `true` when the catalog has no tool names.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Tool names in deterministic insertion order.
    pub fn iter(&self) -> impl Iterator<Item = &str> + '_ {
        self.names.iter().map(String::as_str)
    }

    /// Tool names in deterministic insertion order.
    ///
    /// Alias for [`ToolCatalog::iter`].
    pub fn names(&self) -> impl Iterator<Item = &str> + '_ {
        self.iter()
    }

    /// Tool names as a borrowed slice in deterministic insertion order.
    pub fn as_slice(&self) -> &[String] {
        &self.names
    }
}

impl<S> FromIterator<S> for ToolCatalog
where
    S: Into<String>,
{
    fn from_iter<T: IntoIterator<Item = S>>(iter: T) -> Self {
        let mut catalog = Self::new();
        for name in iter {
            catalog.insert(name);
        }
        catalog
    }
}

impl<S> Extend<S> for ToolCatalog
where
    S: Into<String>,
{
    fn extend<T: IntoIterator<Item = S>>(&mut self, iter: T) {
        for name in iter {
            self.insert(name);
        }
    }
}

/// Opaque, unique request identifier attached to an emitted tool call.
///
/// Request ids serialize transparently as unsigned integers, compare and hash
/// by identity, and are accepted by [`Command::ResolveTool`] to resolve one
/// live tool request.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct RequestId(u64);

impl RequestId {
    /// Creates a request id from a raw integer value.
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    /// Returns the raw integer encoding of this request id.
    pub fn as_u64(&self) -> u64 {
        self.0
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl FromStr for RequestId {
    type Err = std::num::ParseIntError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value.parse::<u64>().map(Self)
    }
}

/// The statement kind a tool request originated from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolKind {
    /// A `Query(...)` statement fetch.
    Query,
    /// A `Mutation(...)` statement run.
    Mutation,
}

/// One host tool call requested by a runtime revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRequest {
    /// Unique request identifier used to resolve this call.
    pub request_id: RequestId,
    /// Tool name from the host catalog.
    pub tool: String,
    /// Evaluated argument object.
    pub arguments: Object,
    /// Whether the call came from a Query or a Mutation statement.
    pub kind: ToolKind,
}

impl ToolRequest {
    /// Unique request identifier used to resolve this call.
    pub fn request_id(&self) -> RequestId {
        self.request_id
    }

    /// Tool name from the host catalog.
    pub fn tool(&self) -> &str {
        &self.tool
    }

    /// Evaluated argument object.
    pub fn arguments(&self) -> &Object {
        &self.arguments
    }

    /// Whether the call came from a Query or a Mutation statement.
    pub fn kind(&self) -> ToolKind {
        self.kind
    }
}

/// Failure returned by the host for a tool request.
///
/// `code == Some("mcp-error")` maps to the `mcp-error` diagnostic; every other
/// code maps to `tool-error` while preserving `message`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolError {
    /// Optional host error code; `Some("mcp-error")` is special-cased.
    pub code: Option<String>,
    /// Host-provided failure message preserved verbatim.
    pub message: String,
}

impl ToolError {
    /// Creates a tool error with no host-specific code.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            code: None,
            message: message.into(),
        }
    }

    /// Attaches a host error code.
    #[must_use]
    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    /// Optional host error code.
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// Host-provided failure message.
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Result supplied by the host for a live tool request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutcome {
    /// Successful tool result carrying any finite [`Value`].
    Success(Value),
    /// Failed tool result carrying a structured code and host message.
    Error(ToolError),
}

/// Opaque refresh schedule descriptor for a Query with a refresh interval.
///
/// Core emits the descriptor and never owns a timer; the host schedules the
/// refresh and may trigger it through a host command.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RefreshSchedule {
    query: String,
    generation: u64,
    interval_seconds: f64,
}

impl RefreshSchedule {
    pub(crate) fn new(query: impl Into<String>, generation: u64, interval_seconds: f64) -> Self {
        Self {
            query: query.into(),
            generation,
            interval_seconds,
        }
    }

    /// Query statement identity this schedule belongs to.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Query statement identity this schedule belongs to.
    ///
    /// Alias for [`RefreshSchedule::query`].
    pub fn statement_id(&self) -> &str {
        &self.query
    }

    /// Fetch generation this schedule was emitted for.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Requested refresh interval in seconds.
    pub fn interval_seconds(&self) -> f64 {
        self.interval_seconds
    }
}

/// Typed effect emitted by a runtime revision for the host to execute.
#[derive(Debug, Clone, PartialEq)]
pub enum HostEffect {
    /// Execute a tool call and return its outcome via
    /// [`Command::ResolveTool`].
    ToolCall(ToolRequest),
    /// Schedule a host-owned timer for a Query refresh.
    Refresh(RefreshSchedule),
}

/// Typed payload of a structured host event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostEventKind {
    /// `@ToAssistant(message, context?)` continues the conversation.
    ContinueConversation {
        /// Model-facing message text.
        message: String,
        /// Optional arbitrary context value, omitted when absent or null.
        context: Option<Value>,
    },
    /// `@OpenUrl(url)` asks the host to open a URL.
    OpenUrl {
        /// URL to open.
        url: String,
    },
    /// A library-declared custom action.
    CustomAction {
        /// Custom action name without the leading `@`.
        name: String,
        /// Evaluated action parameters in declared key order.
        params: Object,
    },
}

/// One structured host event carrying the form snapshot at the step's moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEvent {
    kind: HostEventKind,
    form_name: Option<String>,
    form_state: Object,
}

impl HostEvent {
    pub(crate) fn new(kind: HostEventKind, form_name: Option<String>, form_state: Object) -> Self {
        Self {
            kind,
            form_name,
            form_state,
        }
    }

    /// Typed event payload.
    pub fn kind(&self) -> &HostEventKind {
        &self.kind
    }

    /// Nearest enclosing form name, when the action ran inside a form.
    pub fn form_name(&self) -> Option<&str> {
        self.form_name.as_deref()
    }

    /// Form state snapshot as of this action step.
    pub fn form_state(&self) -> &Object {
        &self.form_state
    }
}

/// A session command dispatched by the host from the `Ready` mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Updates a field instance's value.
    FieldChange {
        /// Target field component instance path.
        target: InstancePath,
        /// New finite field value.
        value: Value,
    },
    /// Triggers a component's declared action prop.
    TriggerAction {
        /// Target component instance path.
        component: InstancePath,
    },
    /// Submits a form with field-name keyed values.
    SubmitForm {
        /// Target form instance path.
        form: InstancePath,
        /// Field-name keyed patch values.
        patch: Object,
    },
    /// Resolves a live tool request emitted by an effect.
    ResolveTool {
        /// Request identifier from a [`ToolRequest`].
        request_id: RequestId,
        /// Host-provided success or failure outcome.
        outcome: ToolOutcome,
    },
    /// Forces a named Query statement to fetch again when it is known.
    Refresh {
        /// Query statement identity from a [`RefreshSchedule`] or snapshot.
        query: String,
    },
}
