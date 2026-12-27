//! # CrabUI
//!
//! A headless, transport-agnostic Rust engine for [OpenUI Lang].
//!
//! The [`library`] module provides the lossless [`LibrarySpec`] model and
//! OpenUI 1.0 validation into an opaque [`ValidatedLibrary`] view. The
//! [`message`] module parses and builds the tolerant `]]>openui:` message
//! protocol. The [`prompt`] module turns a validated library and
//! [`PromptOptions`] into the deterministic OpenUI 1.0 system prompt.
//! The [`value`] module provides the finite [`Value`], [`Number`], and
//! insertion-ordered [`Object`] vocabulary with checked `serde_json`
//! conversions. The [`validation`] module provides the canonical pure
//! validation-rules checker. The [`parser`] module prepares source text, splits
//! statements, and produces a read-only [`ProgramSnapshot`] with an
//! [`EvaluatedTree`]; [`merge_statements`] applies incremental edit patches,
//! and [`serialize()`] writes canonical OpenUI Lang source back from the
//! evaluated program view. [`diagnostics`] defines the shared [`Diagnostic`]
//! wire value, and [`limits`] defines the [`Limits`] safety configuration.
//! Runtime and channel modules arrive with later feature specs.
//!
//! The [`runtime`] module provides the immutable [`Runtime`], per-message
//! [`Session`] transitions between Streaming and Ready modes, immutable
//! [`RuntimeSnapshot`] values, and revision [`RuntimeOutcome`] deltas. The
//! [`effects`] module defines the host-facing [`HostEffect`], [`HostEvent`],
//! [`ToolCatalog`], and [`Command`] vocabulary; channel crates arrive with
//! later feature specs.
//!
//! [OpenUI Lang]: https://github.com/thesysdev/openui

#![forbid(unsafe_code)]

pub mod diagnostics;
pub mod effects;
pub mod library;
pub mod limits;
pub mod message;
pub mod parser;
pub mod prompt;
pub mod runtime;
pub mod serialize;
pub mod validation;
pub mod value;

pub use diagnostics::{Diagnostic, DiagnosticSource, Span};
pub use effects::{
    Command, HostEffect, HostEvent, HostEventKind, RefreshSchedule, RequestId, ToolCatalog,
    ToolError, ToolKind, ToolOutcome, ToolRequest,
};
pub use library::{
    ComponentGroup, LibraryEntry, LibrarySpec, SpecError, SpecErrors, ValidatedLibrary,
};
pub use limits::Limits;
pub use message::{Message, build_message, parse_message};
pub use parser::{
    ActionCall, Binding, ComponentInstance, CustomFunction, CustomFunctionError, CustomFunctions,
    EvaluatedAction, EvaluatedProp, EvaluatedTree, InstancePath, MergeResult, Node,
    ProgramSnapshot, StatementKind, StatementSummary, StreamParser, StreamSnapshot,
    merge_statements, parse, parse_with, parse_with_functions, parse_with_functions_and_limits,
};
pub use prompt::{PromptOptions, generate_system_prompt};
pub use runtime::{
    ConfigError, FieldComponentProfile, FieldValue, FormComponentProfile, FormFieldSpec, FormSpec,
    MutationError, MutationState, MutationStatus, PersistedMessageState, QueryStatus, Runtime,
    RuntimeConfig, RuntimeMode, RuntimeOutcome, RuntimeProfile, RuntimeSnapshot, Session,
    TriggerActionProfile, ValidationIssue,
};
pub use serialize::{serialize, serialize_tree};
pub use validation::{ValidationResult, ValidationRule, validate_value};
pub use value::{Number, Object, Value};

/// The crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
