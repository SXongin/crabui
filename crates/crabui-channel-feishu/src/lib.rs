//! Feishu (Lark) Card JSON 2.0 channel compiler for CrabUI.
//!
//! The crate's model-facing contract is the Feishu component [`LibrarySpec`]
//! returned by [`feishu_library`], the [`RuntimeProfile`] returned by
//! [`feishu_profile`], and the Feishu system prompt generated from the core
//! OpenUI 1.0 prompt rules.

#![forbid(unsafe_code)]

mod library;
mod profile;

pub use crabui::prompt::ToolDescriptor;
pub use crabui::{
    FieldComponentProfile, FormComponentProfile, FormFieldSpec, FormSpec, LibrarySpec, Object,
    PersistedMessageState, PromptOptions, Runtime, RuntimeConfig, RuntimeProfile, ValidatedLibrary,
    Value,
};
pub use library::feishu_library;
pub use profile::feishu_profile;

/// The crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
