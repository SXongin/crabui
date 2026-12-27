//! Opaque host-persisted runtime state.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::parser::EvalState;
use crate::value::{Object, Value};

/// Opaque serializable runtime state a host persists for one message.
///
/// It carries only `$state` values, pristine markers, and form-field values.
/// Query and mutation results, request ids, suspended plans, validation views,
/// and diagnostics are ephemeral and are never stored here; reopening a fresh
/// session from persisted state re-derives them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedMessageState {
    state: Object,
    pristine: BTreeSet<String>,
    form_fields: BTreeMap<String, BTreeMap<String, Value>>,
}

impl PersistedMessageState {
    pub(crate) fn state(&self) -> &Object {
        &self.state
    }

    pub(crate) fn eval_state(&self) -> EvalState {
        EvalState {
            values: self.state.clone(),
            pristine: self.pristine.clone(),
            query_results: std::collections::BTreeMap::new(),
            mutation_results: std::collections::BTreeMap::new(),
        }
    }

    /// Marks all loaded state values as non-pristine before a fresh Ready
    /// session evaluates its source.
    pub(crate) fn mark_loaded_non_pristine(&mut self) {
        self.pristine.clear();
    }

    /// Replaces the state store and pristine markers from an evaluation.
    pub(crate) fn replace_eval_state(&mut self, state: &EvalState) {
        self.state = state.values.clone();
        self.pristine = state.pristine.clone();
    }

    /// Replaces the store with the evaluated state and marks newly introduced
    /// keys pristine. Existing keys keep their pristine marker, and no key is
    /// ever deleted.
    pub(crate) fn update_from_evaluated(&mut self, evaluated: &Object) {
        for (name, _) in evaluated.iter() {
            if !self.state.contains_key(name) {
                self.pristine.insert(name.to_owned());
            }
        }
        self.state = evaluated.clone();
    }

    /// Merges keys and values produced by one evaluation without deleting
    /// existing keys or changing their pristine markers. Newly introduced keys
    /// inherit the evaluation's pristine marker (undeclared reads auto-declare
    /// pristine nulls, so later declarations may still replace them).
    pub(crate) fn merge_from_eval_state(&mut self, state: &EvalState) {
        for (name, value) in state.values.iter() {
            if !self.state.contains_key(name) && state.pristine.contains(name) {
                self.pristine.insert(name.to_owned());
            }
            self.state.insert(name.to_owned(), value.clone());
        }
    }

    /// Writes one state variable explicitly, clearing its pristine marker even
    /// when the written value equals the current default.
    pub(crate) fn write_state(&mut self, name: &str, value: Value) {
        self.state.insert(name.to_owned(), value);
        self.pristine.remove(name);
    }

    /// Looks up a stored field value by nearest form scope key (empty for the
    /// unnamed page scope) and field name.
    pub(crate) fn field_value(&self, path: &str, name: &str) -> Option<&Value> {
        self.form_fields
            .get(path)
            .and_then(|fields| fields.get(name))
    }

    /// Stores a field value keyed by nearest form scope key (empty for the
    /// unnamed page scope) and field name.
    pub(crate) fn set_field_value(&mut self, path: &str, name: &str, value: Value) {
        self.form_fields
            .entry(path.to_owned())
            .or_default()
            .insert(name.to_owned(), value);
    }
}
