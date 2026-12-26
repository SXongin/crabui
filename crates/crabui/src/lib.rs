//! # CrabUI
//!
//! A headless, transport-agnostic Rust engine for [OpenUI Lang].
//!
//! The [`library`] module provides the lossless [`LibrarySpec`] model and
//! OpenUI 1.0 validation into an opaque [`ValidatedLibrary`] view. Parser,
//! runtime, prompt, and channel modules arrive with later feature specs.
//!
//! [OpenUI Lang]: https://github.com/thesysdev/openui

#![forbid(unsafe_code)]

pub mod diagnostics;
pub mod library;
pub mod limits;

pub use library::{
    ComponentGroup, LibraryEntry, LibrarySpec, SpecError, SpecErrors, ValidatedLibrary,
};

/// The crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
