//! Feishu (Lark) Card JSON 2.0 channel compiler for CrabUI.
//!
//! The crate's model-facing contract is the Feishu component [`LibrarySpec`]
//! returned by [`feishu_library`], the [`RuntimeProfile`] returned by
//! [`feishu_profile`], and the Feishu system prompt returned by
//! [`feishu_system_prompt`].

#![forbid(unsafe_code)]

mod library;
mod profile;
mod prompt;

pub use crabui::prompt::ToolDescriptor;
pub use crabui::{
    FieldComponentProfile, FormComponentProfile, FormFieldSpec, FormSpec, LibrarySpec, Object,
    PersistedMessageState, PromptOptions, Runtime, RuntimeConfig, RuntimeProfile, ValidatedLibrary,
    Value,
};
pub use library::feishu_library;
pub use profile::feishu_profile;
pub use prompt::feishu_system_prompt;

/// The crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
