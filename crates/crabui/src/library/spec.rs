//! Lossless OpenUI 1.0 `LibrarySpec` data model and JSON entry points.

use std::fmt;

use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use serde_path_to_error::{Path, Segment};

use super::error::{SpecError, SpecErrors};

/// Ordered entry map backed by a vector so insertion order is preserved
/// without exposing any third-party map type.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct OrderedEntries(Vec<(String, LibraryEntry)>);

impl OrderedEntries {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn iter(&self) -> impl Iterator<Item = (&str, &LibraryEntry)> {
        self.0.iter().map(|(name, entry)| (name.as_str(), entry))
    }

    fn get(&self, name: &str) -> Option<&LibraryEntry> {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, entry)| entry)
    }

    fn insert(&mut self, name: String, entry: LibraryEntry) {
        if let Some((_, existing)) = self.0.iter_mut().find(|(key, _)| key == &name) {
            *existing = entry;
        } else {
            self.0.push((name, entry));
        }
    }
}

impl Serialize for OrderedEntries {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(self.len()))?;
        for (name, entry) in &self.0 {
            map.serialize_entry(name, entry)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for OrderedEntries {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct EntriesVisitor;

        impl<'de> Visitor<'de> for EntriesVisitor {
            type Value = OrderedEntries;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a map of library entries")
            }

            fn visit_map<A>(self, mut access: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut entries = OrderedEntries::default();
                while let Some((name, entry)) = access.next_entry::<String, LibraryEntry>()? {
                    entries.insert(name, entry);
                }
                Ok(entries)
            }
        }

        deserializer.deserialize_map(EntriesVisitor)
    }
}

/// One stored component, function, or action entry (`signature` and
/// optional `description`) from a `LibrarySpec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryEntry {
    signature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
}

impl LibraryEntry {
    /// Stored one-line signature from the source document.
    ///
    /// Validation rebuilds canonical signatures from the library schema; this
    /// accessor exposes the losslessly stored text.
    pub fn signature(&self) -> &str {
        &self.signature
    }

    /// Stored description, when present.
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }
}

/// One named group that splits the component list into a titled section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentGroup {
    name: String,
    components: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<Vec<String>>,
}

impl ComponentGroup {
    /// Group title.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Component names in this group, in source order.
    pub fn components(&self) -> &[String] {
        &self.components
    }

    /// Optional notes attached to the group, in source order.
    pub fn notes(&self) -> Option<&[String]> {
        self.notes.as_deref()
    }
}

/// Lossless OpenUI 1.0 library specification document.
///
/// Member order is preserved for the raw `schema` document and for the
/// ordered component, function, action, and component-group entries.
/// Unknown fields on the spec object and on its entry objects are rejected;
/// raw JSON Schema subtrees pass through untouched.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LibrarySpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    root: Option<String>,
    schema: Value,
    components: OrderedEntries,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    component_groups: Option<Vec<ComponentGroup>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    functions: Option<OrderedEntries>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    actions: Option<OrderedEntries>,
}

impl LibrarySpec {
    /// Parses a `LibrarySpec` from a JSON string.
    ///
    /// JSON syntax failures produce an `invalid-json` error and shape failures
    /// produce `invalid-shape`; both carry the JSON Pointer path reported by
    /// `serde_path_to_error`.
    pub fn from_json_str(input: &str) -> Result<Self, SpecErrors> {
        let mut deserializer = serde_json::Deserializer::from_str(input);
        match serde_path_to_error::deserialize::<_, Self>(&mut deserializer) {
            Ok(spec) => match deserializer.end() {
                Ok(()) => Ok(spec),
                Err(error) => Err(SpecErrors::single(SpecError::new(
                    "invalid-json",
                    String::new(),
                    error.to_string(),
                ))),
            },
            Err(error) => {
                let path = json_pointer(error.path());
                let inner = error.into_inner();
                let code = match inner.classify() {
                    serde_json::error::Category::Syntax
                    | serde_json::error::Category::Eof
                    | serde_json::error::Category::Io => "invalid-json",
                    serde_json::error::Category::Data => "invalid-shape",
                };
                Err(SpecErrors::single(SpecError::new(
                    code,
                    path,
                    inner.to_string(),
                )))
            }
        }
    }

    /// Parses a `LibrarySpec` from a JSON value, preserving member order.
    ///
    /// Shape failures produce an `invalid-shape` error with the JSON Pointer
    /// path reported by `serde_path_to_error`.
    pub fn from_json_value(value: Value) -> Result<Self, SpecErrors> {
        match serde_path_to_error::deserialize::<_, Self>(value) {
            Ok(spec) => Ok(spec),
            Err(error) => {
                let path = json_pointer(error.path());
                let inner = error.into_inner();
                Err(SpecErrors::single(SpecError::new(
                    "invalid-shape",
                    path,
                    inner.to_string(),
                )))
            }
        }
    }

    /// Optional library identifier.
    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// Optional library version.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    /// Optional root component name.
    pub fn root(&self) -> Option<&str> {
        self.root.as_deref()
    }

    /// Raw ordered JSON Schema document, passed through untouched.
    pub fn schema(&self) -> &Value {
        &self.schema
    }

    /// Component entries in source order.
    pub fn components(&self) -> impl Iterator<Item = (&str, &LibraryEntry)> + '_ {
        self.components.iter()
    }

    /// Looks up one component entry by name.
    pub fn component(&self, name: &str) -> Option<&LibraryEntry> {
        self.components.get(name)
    }

    /// Optional component groups in source order.
    pub fn component_groups(&self) -> Option<&[ComponentGroup]> {
        self.component_groups.as_deref()
    }

    /// Function entries in source order.
    pub fn functions(&self) -> impl Iterator<Item = (&str, &LibraryEntry)> + '_ {
        self.functions.iter().flat_map(|entries| entries.iter())
    }

    /// Looks up one function entry by name.
    pub fn function(&self, name: &str) -> Option<&LibraryEntry> {
        self.functions.as_ref()?.get(name)
    }

    /// Action entries in source order.
    pub fn actions(&self) -> impl Iterator<Item = (&str, &LibraryEntry)> + '_ {
        self.actions.iter().flat_map(|entries| entries.iter())
    }

    /// Looks up one action entry by name.
    pub fn action(&self, name: &str) -> Option<&LibraryEntry> {
        self.actions.as_ref()?.get(name)
    }
}

fn json_pointer(path: &Path) -> String {
    let mut pointer = String::new();
    for segment in path {
        match segment {
            Segment::Map { key } => push_pointer_segment(&mut pointer, key),
            Segment::Seq { index } => {
                pointer.push('/');
                pointer.push_str(&index.to_string());
            }
            Segment::Enum { variant } => push_pointer_segment(&mut pointer, variant),
            Segment::Unknown => {}
        }
    }
    pointer
}

pub(crate) fn push_pointer_segment(pointer: &mut String, segment: &str) {
    pointer.push('/');
    for character in segment.chars() {
        match character {
            '~' => pointer.push_str("~0"),
            '/' => pointer.push_str("~1"),
            other => pointer.push(other),
        }
    }
}

pub(crate) fn child_path(parent: &str, segment: &str) -> String {
    let mut path = String::from(parent);
    push_pointer_segment(&mut path, segment);
    path
}

pub(crate) fn index_pointer(parent: &str, index: usize) -> String {
    format!("{parent}/{index}")
}
