//! # CrabUI
//!
//! A headless, transport-agnostic Rust engine for [OpenUI Lang].
//!
//! The [`library`] module provides the lossless [`LibrarySpec`] model and
//! OpenUI 1.0 validation into an opaque [`ValidatedLibrary`] view. The
//! [`diagnostics`] module defines the shared [`Diagnostic`] wire value, and
//! [`limits`] defines the [`Limits`] safety configuration. Parser, runtime,
//! prompt, and channel modules arrive with later feature specs.
//!
//! [OpenUI Lang]: https://github.com/thesysdev/openui

#![forbid(unsafe_code)]

pub mod diagnostics;
pub mod library;
pub mod limits;
pub mod message;

pub use diagnostics::{Diagnostic, DiagnosticSource};
pub use library::{
    ComponentGroup, LibraryEntry, LibrarySpec, SpecError, SpecErrors, ValidatedLibrary,
};
pub use limits::Limits;
pub use message::{Message, parse_message};

/// The crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
