//! Immutable runtime snapshots and revision outcomes.

use crate::diagnostics::Diagnostic;
use crate::effects::{HostEffect, HostEvent};
use crate::parser::EvaluatedTree;
use crate::value::Object;

use super::RuntimeMode;

/// Immutable result of one runtime evaluation revision.
///
/// A snapshot exposes the evaluated tree, current public state values, source
/// state defaults, the full ordered diagnostics list, the lifecycle mode, and
/// the monotonic session revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeSnapshot {
    evaluated_tree: EvaluatedTree,
    state: Object,
    state_defaults: Object,
    diagnostics: Vec<Diagnostic>,
    mode: RuntimeMode,
    revision: u64,
}

impl RuntimeSnapshot {
    pub(crate) fn new(
        evaluated_tree: EvaluatedTree,
        state: Object,
        state_defaults: Object,
        diagnostics: Vec<Diagnostic>,
        mode: RuntimeMode,
        revision: u64,
    ) -> Self {
        Self {
            evaluated_tree,
            state,
            state_defaults,
            diagnostics,
            mode,
            revision,
        }
    }

    /// Read-only evaluated program tree for the current revision.
    pub fn evaluated_tree(&self) -> &EvaluatedTree {
        &self.evaluated_tree
    }

    /// Read-only evaluated program tree for the current revision.
    ///
    /// Alias for [`RuntimeSnapshot::evaluated_tree`].
    pub fn tree(&self) -> &EvaluatedTree {
        &self.evaluated_tree
    }

    /// Current public `$state` values in deterministic insertion order.
    pub fn state(&self) -> &Object {
        &self.state
    }

    /// State declaration defaults evaluated in the current revision.
    pub fn state_defaults(&self) -> &Object {
        &self.state_defaults
    }

    /// Full ordered diagnostics for the current revision.
    ///
    /// Parser diagnostics come before runtime diagnostics, with deterministic
    /// path/code tie-breaks inside each source stage.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Current lifecycle mode.
    pub fn mode(&self) -> RuntimeMode {
        self.mode
    }

    /// Monotonic session revision this snapshot belongs to.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Serializes this snapshot canonically through the Spec 2 serializer.
    pub fn serialize(&self, library: &crate::library::ValidatedLibrary) -> String {
        crate::serialize::serialize(self, library)
    }
}

/// Outcome of one accepted session operation or diagnostic no-op.
///
/// Effects and events belong only to the current revision. Diagnostics carry
/// only entries newly added or changed in that revision (never removals); a
/// no-op carries the diagnostic explaining the rejection.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RuntimeOutcome {
    /// Host effects produced by the current revision.
    pub effects: Vec<HostEffect>,
    /// Host events produced by the current revision.
    pub events: Vec<HostEvent>,
    /// Diagnostics newly added or changed in the current revision.
    pub diagnostics: Vec<Diagnostic>,
    /// Lifecycle mode after the operation.
    pub mode: RuntimeMode,
    /// Monotonic revision after the operation.
    pub revision: u64,
}

impl Default for RuntimeOutcome {
    fn default() -> Self {
        Self {
            effects: Vec::new(),
            events: Vec::new(),
            diagnostics: Vec::new(),
            mode: RuntimeMode::Streaming,
            revision: 0,
        }
    }
}
