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
        }
    }

    /// Marks all loaded state values as non-pristine before a fresh Ready
    /// session evaluates its source.
    pub(crate) fn mark_loaded_non_pristine(&mut self) {
        self.pristine.clear();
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

}
