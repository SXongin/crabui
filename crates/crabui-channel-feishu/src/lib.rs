//! Feishu (Lark) Card JSON 2.0 channel compiler for CrabUI.
//!
//! The crate's model-facing contract is the Feishu component [`LibrarySpec`]
//! returned by [`feishu_library`], the [`RuntimeProfile`] returned by
//! [`feishu_profile`], and the Feishu system prompt returned by
//! [`feishu_system_prompt`]. Hosts drive per-message sessions through
//! [`FeishuChannel`], rendering [`FeishuCard`] documents and persisting only
//! [`MessageRecord`] values.

#![forbid(unsafe_code)]

mod callback;
mod card;
mod channel;
mod library;
mod profile;
mod prompt;
mod render;
mod validator;

pub use callback::{CallbackError, decode_card_action};
pub use card::FeishuCard;
pub use channel::{
    FeishuChannel, FeishuConfig, FeishuSession, Interaction, MessageRecord, RenderResult,
};
pub use crabui::ValidationIssue as FormValidationIssue;
pub use crabui::prompt::ToolDescriptor;
pub use crabui::{
    ActionCall, Binding, Command, ComponentInstance, ConfigError, CustomFunction,
    CustomFunctionError, CustomFunctions, Diagnostic, DiagnosticSource, EvaluatedAction,
    EvaluatedProp, EvaluatedTree, FieldComponentProfile, FieldValue, FormComponentProfile,
    FormFieldSpec, FormSpec, HostEffect, HostEvent, HostEventKind, InstancePath, LibrarySpec,
    Limits, MutationError, MutationState, MutationStatus, Node, Number, Object,
    PersistedMessageState, ProgramSnapshot, PromptOptions, QueryStatus, RefreshSchedule, RequestId,
    Runtime, RuntimeConfig, RuntimeMode, RuntimeOutcome, RuntimeProfile, RuntimeSnapshot, Span,
    ToolCatalog, ToolError, ToolKind, ToolOutcome, ToolRequest, TriggerActionProfile,
    ValidatedLibrary, Value,
};
pub use library::feishu_library;
pub use profile::feishu_profile;
pub use prompt::feishu_system_prompt;
pub use validator::{ValidationErrors, ValidationIssue, validate_feishu};

/// The crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
