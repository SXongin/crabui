//! Lossless OpenUI 1.0 `LibrarySpec` data model and JSON entry points.

use std::fmt;

use serde::de::{self, MapAccess, Visitor};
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

const ENTRY_FIELDS: &[&str] = &["signature", "description"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryField {
    Signature,
    Description,
}

impl<'de> Deserialize<'de> for EntryField {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct FieldVisitor;

        impl Visitor<'_> for FieldVisitor {
            type Value = EntryField;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("`signature` or `description`")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                match value {
                    "signature" => Ok(EntryField::Signature),
                    "description" => Ok(EntryField::Description),
                    other => Err(E::unknown_field(other, ENTRY_FIELDS)),
                }
            }
        }

        deserializer.deserialize_identifier(FieldVisitor)
    }
}

/// One stored component, function, or action entry (`signature` and
/// optional `description`) from a `LibrarySpec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    signature: String,
    description: Option<String>,
    member_order: Vec<EntryField>,
}

impl<'de> Deserialize<'de> for LibraryEntry {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct EntryVisitor;

        impl<'de> Visitor<'de> for EntryVisitor {
            type Value = LibraryEntry;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a library entry object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut signature: Option<String> = None;
                let mut description: Option<Option<String>> = None;
                let mut member_order = Vec::new();
                while let Some(field) = map.next_key::<EntryField>()? {
                    match field {
                        EntryField::Signature => {
                            if signature.is_some() {
                                return Err(de::Error::duplicate_field("signature"));
                            }
                            signature = Some(map.next_value()?);
                            member_order.push(field);
                        }
                        EntryField::Description => {
                            if description.is_some() {
                                return Err(de::Error::duplicate_field("description"));
                            }
                            description = Some(map.next_value()?);
                            member_order.push(field);
                        }
                    }
                }
                let signature = signature.ok_or_else(|| de::Error::missing_field("signature"))?;
                Ok(LibraryEntry {
                    signature,
                    description: description.unwrap_or(None),
                    member_order,
                })
            }
        }

        deserializer.deserialize_struct("LibraryEntry", ENTRY_FIELDS, EntryVisitor)
    }
}

impl Serialize for LibraryEntry {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(self.member_order.len()))?;
        for field in &self.member_order {
            match field {
                EntryField::Signature => map.serialize_entry("signature", &self.signature)?,
                EntryField::Description => map.serialize_entry("description", &self.description)?,
            }
        }
        map.end()
    }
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

const GROUP_FIELDS: &[&str] = &["name", "components", "notes"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupField {
    Name,
    Components,
    Notes,
}

impl<'de> Deserialize<'de> for GroupField {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct FieldVisitor;

        impl Visitor<'_> for FieldVisitor {
            type Value = GroupField;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("`name`, `components`, or `notes`")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                match value {
                    "name" => Ok(GroupField::Name),
                    "components" => Ok(GroupField::Components),
                    "notes" => Ok(GroupField::Notes),
                    other => Err(E::unknown_field(other, GROUP_FIELDS)),
                }
            }
        }

        deserializer.deserialize_identifier(FieldVisitor)
    }
}

/// One named group that splits the component list into a titled section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentGroup {
    name: String,
    components: Vec<String>,
    notes: Option<Vec<String>>,
    member_order: Vec<GroupField>,
}

impl<'de> Deserialize<'de> for ComponentGroup {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct GroupVisitor;

        impl<'de> Visitor<'de> for GroupVisitor {
            type Value = ComponentGroup;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a component group object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut name: Option<String> = None;
                let mut components: Option<Vec<String>> = None;
                let mut notes: Option<Option<Vec<String>>> = None;
                let mut member_order = Vec::new();
                while let Some(field) = map.next_key::<GroupField>()? {
                    match field {
                        GroupField::Name => {
                            if name.is_some() {
                                return Err(de::Error::duplicate_field("name"));
                            }
                            name = Some(map.next_value()?);
                            member_order.push(field);
                        }
                        GroupField::Components => {
                            if components.is_some() {
                                return Err(de::Error::duplicate_field("components"));
                            }
                            components = Some(map.next_value()?);
                            member_order.push(field);
                        }
                        GroupField::Notes => {
                            if notes.is_some() {
                                return Err(de::Error::duplicate_field("notes"));
                            }
                            notes = Some(map.next_value()?);
                            member_order.push(field);
                        }
                    }
                }
                let name = name.ok_or_else(|| de::Error::missing_field("name"))?;
                let components =
                    components.ok_or_else(|| de::Error::missing_field("components"))?;
                Ok(ComponentGroup {
                    name,
                    components,
                    notes: notes.unwrap_or(None),
                    member_order,
                })
            }
        }

        deserializer.deserialize_struct("ComponentGroup", GROUP_FIELDS, GroupVisitor)
    }
}

impl Serialize for ComponentGroup {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(self.member_order.len()))?;
        for field in &self.member_order {
            match field {
                GroupField::Name => map.serialize_entry("name", &self.name)?,
                GroupField::Components => map.serialize_entry("components", &self.components)?,
                GroupField::Notes => map.serialize_entry("notes", &self.notes)?,
            }
        }
        map.end()
    }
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

const SPEC_FIELDS: &[&str] = &[
    "id",
    "version",
    "root",
    "schema",
    "components",
    "componentGroups",
    "functions",
    "actions",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpecField {
    Id,
    Version,
    Root,
    Schema,
    Components,
    ComponentGroups,
    Functions,
    Actions,
}

impl<'de> Deserialize<'de> for SpecField {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct FieldVisitor;

        impl Visitor<'_> for FieldVisitor {
            type Value = SpecField;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a LibrarySpec field name")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                match value {
                    "id" => Ok(SpecField::Id),
                    "version" => Ok(SpecField::Version),
                    "root" => Ok(SpecField::Root),
                    "schema" => Ok(SpecField::Schema),
                    "components" => Ok(SpecField::Components),
                    "componentGroups" => Ok(SpecField::ComponentGroups),
                    "functions" => Ok(SpecField::Functions),
                    "actions" => Ok(SpecField::Actions),
                    other => Err(E::unknown_field(other, SPEC_FIELDS)),
                }
            }
        }

        deserializer.deserialize_identifier(FieldVisitor)
    }
}

/// Lossless OpenUI 1.0 library specification document.
///
/// Member order is preserved for the raw `schema` document, for the spec
/// object itself, and for component, function, action, entry, and group
/// objects. Unknown fields on the spec object and on its entry objects are
/// rejected; raw JSON Schema subtrees pass through untouched.
#[derive(Debug, Clone, PartialEq)]
pub struct LibrarySpec {
    id: Option<String>,
    version: Option<String>,
    root: Option<String>,
    schema: Value,
    components: OrderedEntries,
    component_groups: Option<Vec<ComponentGroup>>,
    functions: Option<OrderedEntries>,
    actions: Option<OrderedEntries>,
    member_order: Vec<SpecField>,
}

impl<'de> Deserialize<'de> for LibrarySpec {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SpecVisitor;

        impl<'de> Visitor<'de> for SpecVisitor {
            type Value = LibrarySpec;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a LibrarySpec object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut id: Option<Option<String>> = None;
                let mut version: Option<Option<String>> = None;
                let mut root: Option<Option<String>> = None;
                let mut schema: Option<Value> = None;
                let mut components: Option<OrderedEntries> = None;
                let mut component_groups: Option<Option<Vec<ComponentGroup>>> = None;
                let mut functions: Option<Option<OrderedEntries>> = None;
                let mut actions: Option<Option<OrderedEntries>> = None;
                let mut member_order = Vec::new();
                while let Some(field) = map.next_key::<SpecField>()? {
                    match field {
                        SpecField::Id => {
                            if id.is_some() {
                                return Err(de::Error::duplicate_field("id"));
                            }
                            id = Some(map.next_value()?);
                            member_order.push(field);
                        }
                        SpecField::Version => {
                            if version.is_some() {
                                return Err(de::Error::duplicate_field("version"));
                            }
                            version = Some(map.next_value()?);
                            member_order.push(field);
                        }
                        SpecField::Root => {
                            if root.is_some() {
                                return Err(de::Error::duplicate_field("root"));
                            }
                            root = Some(map.next_value()?);
                            member_order.push(field);
                        }
                        SpecField::Schema => {
                            if schema.is_some() {
                                return Err(de::Error::duplicate_field("schema"));
                            }
                            schema = Some(map.next_value()?);
                            member_order.push(field);
                        }
                        SpecField::Components => {
                            if components.is_some() {
                                return Err(de::Error::duplicate_field("components"));
                            }
                            components = Some(map.next_value()?);
                            member_order.push(field);
                        }
                        SpecField::ComponentGroups => {
                            if component_groups.is_some() {
                                return Err(de::Error::duplicate_field("componentGroups"));
                            }
                            component_groups = Some(map.next_value()?);
                            member_order.push(field);
                        }
                        SpecField::Functions => {
                            if functions.is_some() {
                                return Err(de::Error::duplicate_field("functions"));
                            }
                            functions = Some(map.next_value()?);
                            member_order.push(field);
                        }
                        SpecField::Actions => {
                            if actions.is_some() {
                                return Err(de::Error::duplicate_field("actions"));
                            }
                            actions = Some(map.next_value()?);
                            member_order.push(field);
                        }
                    }
                }
                let schema = schema.ok_or_else(|| de::Error::missing_field("schema"))?;
                let components =
                    components.ok_or_else(|| de::Error::missing_field("components"))?;
                Ok(LibrarySpec {
                    id: id.unwrap_or(None),
                    version: version.unwrap_or(None),
                    root: root.unwrap_or(None),
                    schema,
                    components,
                    component_groups: component_groups.unwrap_or(None),
                    functions: functions.unwrap_or(None),
                    actions: actions.unwrap_or(None),
                    member_order,
                })
            }
        }

        deserializer.deserialize_struct("LibrarySpec", SPEC_FIELDS, SpecVisitor)
    }
}

impl Serialize for LibrarySpec {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(self.member_order.len()))?;
        for field in &self.member_order {
            match field {
                SpecField::Id => map.serialize_entry("id", &self.id)?,
                SpecField::Version => map.serialize_entry("version", &self.version)?,
                SpecField::Root => map.serialize_entry("root", &self.root)?,
                SpecField::Schema => map.serialize_entry("schema", &self.schema)?,
                SpecField::Components => map.serialize_entry("components", &self.components)?,
                SpecField::ComponentGroups => {
                    map.serialize_entry("componentGroups", &self.component_groups)?;
                }
                SpecField::Functions => map.serialize_entry("functions", &self.functions)?,
                SpecField::Actions => map.serialize_entry("actions", &self.actions)?,
            }
        }
        map.end()
    }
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
