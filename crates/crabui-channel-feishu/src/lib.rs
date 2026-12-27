//! Feishu (Lark) Card JSON 2.0 channel compiler for CrabUI.
//!
//! The crate's model-facing contract is the Feishu component [`LibrarySpec`]
//! returned by [`feishu_library`], the Feishu runtime profile, and the Feishu
//! system prompt generated from the core OpenUI 1.0 prompt rules.

#![forbid(unsafe_code)]

mod library;

pub use crabui::LibrarySpec;
pub use library::feishu_library;

/// The crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
