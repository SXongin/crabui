//! The synchronous OpenUI 1.0 runtime: immutable configuration, per-message
//! sessions, immutable snapshots, and revision outcomes.
//!
//! A [`Runtime`] owns a validated library and host [`RuntimeConfig`] and opens
//! independent per-message [`Session`] values in `Streaming` or `Ready` mode.
//! Each accepted mutating session operation produces one [`RuntimeOutcome`]
//! with a monotonic revision, effects, events, and only newly added or changed
//! diagnostics; rejected operations are diagnostic no-ops.

mod config;
mod profile;

use crate::library::ValidatedLibrary;

pub use config::{ConfigError, RuntimeConfig};
pub use profile::{
    FieldComponentProfile, FormComponentProfile, RuntimeProfile, TriggerActionProfile,
};

/// An immutable, `Send + Sync` runtime configuration bound to a validated
/// library.
#[derive(Debug, Clone)]
pub struct Runtime {
    library: ValidatedLibrary,
    config: RuntimeConfig,
}

impl Runtime {
    /// Creates a runtime for `library` after validating `config`.
    ///
    /// Invalid profiles referring to unknown components or props or
    /// conflicting form/field/trigger mappings return a deterministic
    /// [`ConfigError`].
    pub fn new(library: ValidatedLibrary, config: RuntimeConfig) -> Result<Self, ConfigError> {
        config::validate_profile(&library, &config.profile)?;
        Ok(Self { library, config })
    }
}

/// The lifecycle mode of a runtime session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeMode {
    /// A streaming preview that accepts appended chunks and owns no effects.
    Streaming,
    /// A finalized program that accepts commands and renders the evaluated
    /// tree.
    Ready,
}

/// A per-message runtime session opened from a [`Runtime`].
#[derive(Debug)]
pub struct Session {
    _private: (),
}
