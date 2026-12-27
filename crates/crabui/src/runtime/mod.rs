//! The synchronous OpenUI 1.0 runtime: immutable configuration, per-message
//! sessions, immutable snapshots, and revision outcomes.
//!
//! A [`Runtime`] owns a validated library and host [`RuntimeConfig`] and opens
//! independent per-message [`Session`] values in `Streaming` or `Ready` mode.
//! Each accepted mutating session operation produces one [`RuntimeOutcome`]
//! with a monotonic revision, effects, events, and only newly added or changed
//! diagnostics; rejected operations are diagnostic no-ops.

mod config;
mod forms;
mod mutations;
mod persisted;
mod profile;
mod queries;
mod session;
mod snapshot;

use crate::library::ValidatedLibrary;

pub use crate::effects::Command;

pub use config::{ConfigError, RuntimeConfig};
pub use forms::{FormFieldSpec, FormSpec, ValidationIssue};
pub use mutations::{MutationError, MutationState, MutationStatus};
pub use persisted::PersistedMessageState;
pub use profile::{
    FieldComponentProfile, FormComponentProfile, RuntimeProfile, TriggerActionProfile,
};
pub use queries::QueryStatus;
pub use session::Session;
pub use snapshot::{FieldValue, RuntimeOutcome, RuntimeSnapshot};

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

    /// Opens a new Streaming session at revision 0.
    pub fn streaming(&self) -> (Session, RuntimeOutcome) {
        Session::streaming(self.library.clone(), self.config.clone())
    }

    /// Opens a new Ready session at revision 0 from `source` and persisted
    /// state.
    pub fn ready(
        &self,
        source: &str,
        persisted: PersistedMessageState,
    ) -> (Session, RuntimeOutcome) {
        Session::ready(self.library.clone(), self.config.clone(), source, persisted)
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
