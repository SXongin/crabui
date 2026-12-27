//! Immutable runtime snapshots and revision outcomes.

use crate::diagnostics::Diagnostic;
use crate::effects::{HostEffect, HostEvent};
use crate::parser::{EvaluatedTree, InstancePath};
use crate::value::{Object, Value};

use super::RuntimeMode;
use super::forms::{FormSpec, ValidationIssue};
use super::mutations::MutationStatus;
use super::queries::QueryStatus;

/// Read-only page-level field value with its profile component type.
///
/// Each entry identifies one evaluated field component instance by its
/// deterministic [`InstancePath`] and profile field name, and exposes the
/// finite current field value plus the channel-facing component type string
/// from the runtime profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldValue {
    instance_path: InstancePath,
    name: String,
    value: Value,
    component_type: String,
}

impl FieldValue {
    pub(crate) fn new(
        instance_path: InstancePath,
        name: String,
        value: Value,
        component_type: String,
    ) -> Self {
        Self {
            instance_path,
            name,
            value,
            component_type,
        }
    }

    /// Deterministic instance path of the field component.
    pub fn instance_path(&self) -> &InstancePath {
        &self.instance_path
    }

    /// Field name from the profile-declared field name prop.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Current finite field value.
    pub fn value(&self) -> &Value {
        &self.value
    }

    /// Channel-facing component type string from the runtime profile.
    pub fn component_type(&self) -> &str {
        &self.component_type
    }
}

/// Immutable result of one runtime evaluation revision.
///
/// A snapshot exposes the evaluated tree, current public state values, source
/// state defaults, field values with their profile component types, form
/// descriptors, field validation issues, query status views, the full ordered
/// diagnostics list, the lifecycle mode, and the monotonic session revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeSnapshot {
    evaluated_tree: EvaluatedTree,
    state: Object,
    state_defaults: Object,
    field_values: Vec<FieldValue>,
    forms: Vec<FormSpec>,
    field_issues: Vec<ValidationIssue>,
    queries: Vec<QueryStatus>,
    mutations: Vec<MutationStatus>,
    diagnostics: Vec<Diagnostic>,
    mode: RuntimeMode,
    revision: u64,
}

impl RuntimeSnapshot {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        evaluated_tree: EvaluatedTree,
        state: Object,
        state_defaults: Object,
        field_values: Vec<FieldValue>,
        forms: Vec<FormSpec>,
        field_issues: Vec<ValidationIssue>,
        queries: Vec<QueryStatus>,
        mutations: Vec<MutationStatus>,
        diagnostics: Vec<Diagnostic>,
        mode: RuntimeMode,
        revision: u64,
    ) -> Self {
        Self {
            evaluated_tree,
            state,
            state_defaults,
            field_values,
            forms,
            field_issues,
            queries,
            mutations,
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

    /// Field values in deterministic evaluated-tree order.
    pub fn field_values(&self) -> &[FieldValue] {
        &self.field_values
    }

    /// Form descriptors in deterministic evaluated-tree order.
    pub fn forms(&self) -> &[FormSpec] {
        &self.forms
    }

    /// Looks up one form descriptor by form instance path.
    pub fn form(&self, path: &InstancePath) -> Option<&FormSpec> {
        self.forms.iter().find(|form| form.instance_path() == path)
    }

    /// Structured field validation issues in deterministic evaluated-tree
    /// order, carrying only the first failing canonical rule per field.
    pub fn field_issues(&self) -> &[ValidationIssue] {
        &self.field_issues
    }

    /// Structured field validation issues in deterministic evaluated-tree
    /// order.
    ///
    /// Alias for [`RuntimeSnapshot::field_issues`].
    pub fn validation_issues(&self) -> &[ValidationIssue] {
        &self.field_issues
    }

    /// Query status views in deterministic statement source order.
    pub fn query_statuses(&self) -> &[QueryStatus] {
        &self.queries
    }

    /// Query status views in deterministic statement source order.
    ///
    /// Alias for [`RuntimeSnapshot::query_statuses`].
    pub fn queries(&self) -> &[QueryStatus] {
        &self.queries
    }

    /// Looks up one query status view by query statement name.
    pub fn query_status(&self, name: &str) -> Option<&QueryStatus> {
        self.queries.iter().find(|status| status.name() == name)
    }

    /// Looks up one query status view by query statement name.
    ///
    /// Alias for [`RuntimeSnapshot::query_status`].
    pub fn query(&self, name: &str) -> Option<&QueryStatus> {
        self.query_status(name)
    }

    /// Mutation status views in deterministic statement source order.
    pub fn mutation_statuses(&self) -> &[MutationStatus] {
        &self.mutations
    }

    /// Mutation status views in deterministic statement source order.
    ///
    /// Alias for [`RuntimeSnapshot::mutation_statuses`].
    pub fn mutations(&self) -> &[MutationStatus] {
        &self.mutations
    }

    /// Looks up one mutation status view by mutation statement name.
    pub fn mutation_status(&self, name: &str) -> Option<&MutationStatus> {
        self.mutations.iter().find(|status| status.name() == name)
    }

    /// Looks up one mutation status view by mutation statement name.
    ///
    /// Alias for [`RuntimeSnapshot::mutation_status`].
    pub fn mutation(&self, name: &str) -> Option<&MutationStatus> {
        self.mutation_status(name)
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
