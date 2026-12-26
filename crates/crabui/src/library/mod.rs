//! Lossless [`LibrarySpec`] parsing, OpenUI 1.0 semantic validation, and the
//! opaque [`ValidatedLibrary`] view.
//!
//! A [`LibrarySpec`] keeps the source document losslessly: member order is
//! preserved for the raw library schema and for every ordered component,
//! function, action, and component-group entry. [`LibrarySpec::validate`]
//! checks the OpenUI 1.0 library rules and builds a [`ValidatedLibrary`] whose
//! component, function, and action signatures are rebuilt canonically from the
//! schema (the schema wins over stored signatures), retaining `$binding<...>`
//! markers from stored signatures.

mod error;
mod spec;
mod validate;

pub use error::{SpecError, SpecErrors};
pub use spec::{ComponentGroup, LibraryEntry, LibrarySpec};
pub use validate::ValidatedLibrary;
pub(crate) use validate::{ValidatedAction, ValidatedComponent, ValidatedFunction, ValidatedProp};
