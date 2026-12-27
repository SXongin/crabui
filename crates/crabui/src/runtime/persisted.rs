//! Opaque host-persisted runtime state.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::value::Object;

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
    form_fields: BTreeMap<String, crate::value::Value>,
}

impl PersistedMessageState {
    pub(crate) fn state(&self) -> &Object {
        &self.state
    }

    /// Applies declaration defaults to keys that are absent or still pristine.
    ///
    /// Loaded values are non-pristine and are kept; absent or pristine keys
    /// take the new default in source order; keys are never deleted.
    pub(crate) fn apply_defaults(&mut self, defaults: &Object) {
        for (name, value) in defaults.iter() {
            let replace = match self.state.get(name) {
                None => true,
                Some(_) => self.pristine.contains(name),
            };
            if replace {
                self.state.insert(name.to_owned(), value.clone());
                self.pristine.insert(name.to_owned());
            }
        }
    }
}
