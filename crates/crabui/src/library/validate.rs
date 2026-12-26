//! OpenUI 1.0 library validation and derivation of `ValidatedLibrary`.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Map, Value};

use super::error::{SpecError, SpecErrors};
use super::spec::{LibraryEntry, LibrarySpec, child_path, index_pointer};

const SCHEMA_ACTION_NAMES: [&str; 3] = ["ActionExpression", "OpenUrl", "ToAssistant"];

const RESERVED_NAMES: [&str; 25] = [
    "Query",
    "Mutation",
    "Action",
    "true",
    "false",
    "null",
    "Count",
    "First",
    "Last",
    "Sum",
    "Avg",
    "Min",
    "Max",
    "Filter",
    "Sort",
    "Round",
    "Abs",
    "Floor",
    "Ceil",
    "Each",
    "Set",
    "Reset",
    "Run",
    "ToAssistant",
    "OpenUrl",
];

/// Opaque, `Arc`-backed view of a validated OpenUI 1.0 library.
///
/// Cloning a `ValidatedLibrary` is cheap: all derived metadata is shared
/// behind one reference count. Validation rebuilds component, function, and
/// action signatures canonically from the library schema, with the schema
/// winning over stored signatures while preserving `$binding<...>` markers.
#[derive(Debug, Clone)]
pub struct ValidatedLibrary {
    inner: Arc<ValidatedLibraryInner>,
}

#[derive(Debug)]
struct ValidatedLibraryInner {
    id: Option<String>,
    version: Option<String>,
    root: Option<String>,
    components: Vec<ValidatedComponent>,
    functions: Vec<ValidatedFunction>,
    actions: Vec<ValidatedAction>,
    component_groups: Vec<ValidatedComponentGroup>,
}

#[derive(Debug, Clone)]
#[allow(
    dead_code,
    reason = "consumed by prompt and later parser/runtime modules"
)]
pub(crate) struct ValidatedComponent {
    pub(crate) name: String,
    pub(crate) signature: String,
    pub(crate) description: Option<String>,
    pub(crate) props: Vec<ValidatedProp>,
}

#[derive(Debug, Clone)]
#[allow(dead_code, reason = "consumed by later parser/runtime modules")]
pub(crate) struct ValidatedProp {
    pub(crate) name: String,
    pub(crate) required: bool,
    pub(crate) declared_required: bool,
    pub(crate) has_default: bool,
    pub(crate) binding: bool,
    pub(crate) type_str: String,
    pub(crate) action_refs: Vec<String>,
    pub(crate) schema: Value,
}

#[derive(Debug, Clone)]
#[allow(
    dead_code,
    reason = "consumed by prompt and later parser/runtime modules"
)]
pub(crate) struct ValidatedFunction {
    pub(crate) name: String,
    pub(crate) signature: String,
    pub(crate) description: Option<String>,
    pub(crate) params: Vec<ValidatedProp>,
    pub(crate) returns_type: String,
    pub(crate) returns_schema: Value,
}

#[derive(Debug, Clone)]
#[allow(
    dead_code,
    reason = "consumed by prompt and later parser/runtime modules"
)]
pub(crate) struct ValidatedAction {
    pub(crate) name: String,
    pub(crate) signature: String,
    pub(crate) description: Option<String>,
    pub(crate) params: Vec<ValidatedProp>,
}

#[derive(Debug, Clone)]
#[allow(dead_code, reason = "consumed by prompt generation")]
pub(crate) struct ValidatedComponentGroup {
    pub(crate) name: String,
    pub(crate) components: Vec<String>,
    pub(crate) notes: Option<Vec<String>>,
}

impl ValidatedLibrary {
    /// Optional library identifier.
    pub fn id(&self) -> Option<&str> {
        self.inner.id.as_deref()
    }

    /// Optional library version.
    pub fn version(&self) -> Option<&str> {
        self.inner.version.as_deref()
    }

    /// Optional root component name.
    pub fn root(&self) -> Option<&str> {
        self.inner.root.as_deref()
    }

    /// Canonical schema-derived signature for a component, when present.
    pub fn component_signature(&self, name: &str) -> Option<&str> {
        self.component(name)
            .map(|component| component.signature.as_str())
    }

    /// Effective description for a component (schema description wins over
    /// the stored entry description), when present.
    pub fn component_description(&self, name: &str) -> Option<&str> {
        self.component(name)
            .and_then(|component| component.description.as_deref())
    }

    /// Canonical schema-derived signature for a custom function, when present.
    pub fn function_signature(&self, name: &str) -> Option<&str> {
        self.function(name)
            .map(|function| function.signature.as_str())
    }

    /// Effective description for a custom function, when present.
    pub fn function_description(&self, name: &str) -> Option<&str> {
        self.function(name)
            .and_then(|function| function.description.as_deref())
    }

    /// Canonical schema-derived signature for a custom action, when present.
    pub fn action_signature(&self, name: &str) -> Option<&str> {
        self.action(name).map(|action| action.signature.as_str())
    }

    /// Effective description for a custom action, when present.
    pub fn action_description(&self, name: &str) -> Option<&str> {
        self.action(name)
            .and_then(|action| action.description.as_deref())
    }

    #[allow(dead_code, reason = "consumed by prompt generation")]
    pub(crate) fn components(&self) -> &[ValidatedComponent] {
        &self.inner.components
    }

    #[allow(dead_code, reason = "consumed by prompt generation")]
    pub(crate) fn functions(&self) -> &[ValidatedFunction] {
        &self.inner.functions
    }

    #[allow(dead_code, reason = "consumed by prompt generation")]
    pub(crate) fn actions(&self) -> &[ValidatedAction] {
        &self.inner.actions
    }

    #[allow(dead_code, reason = "consumed by prompt generation")]
    pub(crate) fn component_groups(&self) -> &[ValidatedComponentGroup] {
        &self.inner.component_groups
    }

    pub(crate) fn component(&self, name: &str) -> Option<&ValidatedComponent> {
        self.inner
            .components
            .iter()
            .find(|component| component.name == name)
    }

    pub(crate) fn function(&self, name: &str) -> Option<&ValidatedFunction> {
        self.inner
            .functions
            .iter()
            .find(|function| function.name == name)
    }

    pub(crate) fn action(&self, name: &str) -> Option<&ValidatedAction> {
        self.inner.actions.iter().find(|action| action.name == name)
    }
}

impl LibrarySpec {
    /// Validates this specification against the OpenUI 1.0 library rules and
    /// returns the derived [`ValidatedLibrary`] without mutating the spec.
    ///
    /// Semantic validation collects every issue in deterministic source/schema
    /// order into [`SpecErrors`].
    pub fn validate(&self) -> Result<ValidatedLibrary, SpecErrors> {
        let mut validator = Validator {
            spec: self,
            errors: Vec::new(),
        };
        validator.validate_all();
        if validator.errors.is_empty() {
            Ok(build_validated(self))
        } else {
            Err(SpecErrors::from_vec(validator.errors))
        }
    }
}

struct Validator<'a> {
    spec: &'a LibrarySpec,
    errors: Vec<SpecError>,
}

impl<'a> Validator<'a> {
    fn push_error(&mut self, code: &'static str, path: String, message: impl Into<String>) {
        self.errors.push(SpecError::new(code, path, message.into()));
    }

    fn validate_all(&mut self) {
        self.validate_stored_names();

        if let Some(root) = self.spec.root() {
            if self.spec.component(root).is_none() {
                self.push_error(
                    "missing-component",
                    "/root".to_owned(),
                    format!("Root component \"{root}\" is not defined in components."),
                );
            }
        }

        if let Some(groups) = self.spec.component_groups() {
            for (group_index, group) in groups.iter().enumerate() {
                for (member_index, member) in group.components().iter().enumerate() {
                    if self.spec.component(member).is_none() {
                        self.push_error(
                            "missing-component",
                            format!("/componentGroups/{group_index}/components/{member_index}"),
                            format!(
                                "Component group \"{}\" references unknown component \"{member}\".",
                                group.name()
                            ),
                        );
                    }
                }
            }
        }

        self.validate_schema();
        self.validate_binding_markers();
    }

    fn validate_stored_names(&mut self) {
        for (name, _) in self.spec.components() {
            self.validate_declared_name("Component", name, "/components");
        }
        for (name, _) in self.spec.functions() {
            self.validate_declared_name("Function", name, "/functions");
        }
        for (name, _) in self.spec.actions() {
            self.validate_declared_name("Action", name, "/actions");
        }
    }

    fn validate_declared_name(&mut self, kind: &str, name: &str, parent_path: &str) {
        let path = child_path(parent_path, name);
        if RESERVED_NAMES.contains(&name) {
            self.push_error(
                "reserved-name",
                path,
                format!("{kind} name \"{name}\" is reserved by OpenUI."),
            );
        } else if !is_uppercase_identifier(name) {
            self.push_error(
                "invalid-name",
                path,
                format!(
                    "{kind} name \"{name}\" must start with an uppercase letter and match [A-Za-z_][A-Za-z0-9_]*."
                ),
            );
        }
    }

    fn validate_schema(&mut self) {
        let Some(schema_obj) = self.spec.schema().as_object() else {
            self.push_error(
                "invalid-schema",
                "/schema".to_owned(),
                "schema must be a JSON object.",
            );
            return;
        };

        let properties_map = match schema_obj.get("properties") {
            Some(Value::Object(map)) => Some(map),
            Some(_) => {
                self.push_error(
                    "invalid-schema",
                    "/schema/properties".to_owned(),
                    "schema.properties must be an object keyed by component name.",
                );
                None
            }
            None => {
                self.push_error(
                    "invalid-schema",
                    "/schema/properties".to_owned(),
                    "schema.properties is required and must be an object keyed by component name.",
                );
                None
            }
        };

        let defs_map = match schema_obj.get("$defs") {
            Some(Value::Object(map)) => Some(map),
            Some(_) => {
                self.push_error(
                    "invalid-schema",
                    "/schema/$defs".to_owned(),
                    "schema.$defs must be an object.",
                );
                None
            }
            None => {
                self.push_error(
                    "invalid-schema",
                    "/schema/$defs".to_owned(),
                    "schema.$defs is required and must be an object.",
                );
                None
            }
        };

        if let Some(properties) = properties_map {
            for (name, value) in properties {
                let path = child_path("/schema/properties", name);
                let Some(property_obj) = value.as_object() else {
                    self.push_error(
                        "invalid-schema",
                        path,
                        format!("schema.properties.{name} must be an object schema."),
                    );
                    continue;
                };
                let ref_path = child_path(&path, "$ref");
                let expected_ref = format!("#/$defs/{name}");
                match property_obj.get("$ref") {
                    Some(Value::String(text)) if text == &expected_ref => {}
                    Some(Value::String(text)) => self.push_error(
                        "invalid-schema",
                        ref_path,
                        format!(
                            "schema.properties.{name} must reference \"{expected_ref}\", found \"{text}\"."
                        ),
                    ),
                    Some(_) => self.push_error(
                        "invalid-schema",
                        ref_path,
                        "schema properties $ref must be a string.".to_owned(),
                    ),
                    None => self.push_error(
                        "invalid-schema",
                        ref_path,
                        format!(
                            "schema.properties.{name} must be a $ref to \"{expected_ref}\"."
                        ),
                    ),
                }
            }
        }

        let (functions_map, functions_valid) = self.section_map(schema_obj, "functions");
        let (actions_map, actions_valid) = self.section_map(schema_obj, "actions");

        let schema_component_names: Vec<String> = properties_map
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        let component_set: HashSet<String> = schema_component_names.iter().cloned().collect();
        let mut action_names = vec![
            "ActionExpression".to_owned(),
            "OpenUrl".to_owned(),
            "ToAssistant".to_owned(),
        ];
        if let Some(actions) = actions_map {
            action_names.extend(actions.keys().cloned());
        }
        let action_set: HashSet<String> = action_names.iter().cloned().collect();

        if properties_map.is_some() {
            for (name, _) in self.spec.components() {
                if !component_set.contains(name) {
                    self.push_error(
                        "invalid-schema",
                        child_path("/components", name),
                        format!("Component \"{name}\" is not defined in schema.properties."),
                    );
                }
            }
            for name in &schema_component_names {
                if self.spec.component(name).is_none() {
                    self.push_error(
                        "invalid-schema",
                        child_path("/components", name),
                        format!(
                            "Component \"{name}\" from schema.properties is missing from components."
                        ),
                    );
                }
            }
        }

        if let (Some(properties), Some(defs)) = (properties_map, defs_map) {
            for name in properties.keys() {
                let def_path = child_path("/schema/$defs", name);
                match defs.get(name) {
                    Some(def_value) => self.validate_component_def(
                        name,
                        def_value,
                        &def_path,
                        Some(defs),
                        &component_set,
                        &action_set,
                    ),
                    None => self.push_error(
                        "invalid-schema",
                        def_path,
                        format!("schema.$defs is missing an entry for component \"{name}\"."),
                    ),
                }
            }
            for (name, value) in defs {
                if !component_set.contains(name) {
                    let path = child_path("/schema/$defs", name);
                    self.walk_schema_refs(value, &path, Some(defs), &component_set, &action_set);
                }
            }
        } else if let Some(defs) = defs_map {
            for (name, value) in defs {
                let path = child_path("/schema/$defs", name);
                self.walk_schema_refs(value, &path, Some(defs), &component_set, &action_set);
            }
        }

        if functions_valid {
            self.validate_function_section(functions_map, defs_map, &component_set, &action_set);
        }
        if actions_valid {
            self.validate_action_section(actions_map, defs_map, &component_set, &action_set);
        }
    }

    fn section_map<'b>(
        &mut self,
        schema_obj: &'b Map<String, Value>,
        key: &str,
    ) -> (Option<&'b Map<String, Value>>, bool) {
        match schema_obj.get(key) {
            None => (None, true),
            Some(Value::Object(map)) => (Some(map), true),
            Some(_) => {
                self.push_error(
                    "invalid-schema",
                    child_path("/schema", key),
                    format!("schema.{key} must be an object."),
                );
                (None, false)
            }
        }
    }

    fn validate_component_def(
        &mut self,
        name: &str,
        def_value: &Value,
        path: &str,
        defs: Option<&Map<String, Value>>,
        component_names: &HashSet<String>,
        action_names: &HashSet<String>,
    ) {
        let Some(def_obj) = def_value.as_object() else {
            self.push_error(
                "invalid-schema",
                path.to_owned(),
                format!("Component schema \"{name}\" must be an object."),
            );
            return;
        };
        self.validate_object_type(def_obj, path, &format!("Component schema \"{name}\""));
        if let Some(description) = def_obj.get("description") {
            if !description.is_string() {
                self.push_error(
                    "invalid-schema",
                    child_path(path, "description"),
                    format!("Component schema \"{name}\" description must be a string."),
                );
            }
        }
        self.validate_properties_and_required(def_obj, path, &format!("component \"{name}\""));
        self.walk_schema_refs(def_value, path, defs, component_names, action_names);
    }

    fn validate_object_type(&mut self, object: &Map<String, Value>, path: &str, owner: &str) {
        match object.get("type") {
            Some(Value::String(type_name)) if type_name == "object" => {}
            Some(_) => self.push_error(
                "invalid-schema",
                child_path(path, "type"),
                format!("{owner} must have type \"object\"."),
            ),
            None => self.push_error(
                "invalid-schema",
                child_path(path, "type"),
                format!("{owner} must declare type \"object\"."),
            ),
        }
    }

    fn validate_properties_and_required(
        &mut self,
        schema_obj: &Map<String, Value>,
        schema_path: &str,
        owner: &str,
    ) {
        let properties_path = child_path(schema_path, "properties");
        let properties_map = match schema_obj.get("properties") {
            Some(Value::Object(map)) => Some(map),
            Some(_) => {
                self.push_error(
                    "invalid-schema",
                    properties_path.clone(),
                    format!("{owner} properties must be an object keyed by prop name."),
                );
                None
            }
            None => None,
        };

        let required_path = child_path(schema_path, "required");
        let mut required_names: Vec<(usize, String)> = Vec::new();
        match schema_obj.get("required") {
            None => {}
            Some(Value::Array(items)) => {
                for (index, item) in items.iter().enumerate() {
                    match item.as_str() {
                        Some(name) => required_names.push((index, name.to_owned())),
                        None => self.push_error(
                            "invalid-schema",
                            index_pointer(&required_path, index),
                            format!("{owner} required entries must be property names."),
                        ),
                    }
                }
            }
            Some(_) => self.push_error(
                "invalid-schema",
                required_path.clone(),
                format!("{owner} required must be an array of property names."),
            ),
        }

        if let Some(properties) = properties_map {
            for (index, required_name) in &required_names {
                if !properties.contains_key(required_name) {
                    self.push_error(
                        "invalid-schema",
                        index_pointer(&required_path, *index),
                        format!(
                            "{owner} lists required prop \"{required_name}\" that is not in properties."
                        ),
                    );
                }
            }

            let mut seen_optional = false;
            for (prop_name, prop_schema) in properties {
                let listed_required = required_names.iter().any(|(_, name)| name == prop_name);
                let has_default = prop_schema
                    .as_object()
                    .is_some_and(|object| object.contains_key("default"));
                let effective_required = listed_required && !has_default;
                if effective_required && seen_optional {
                    self.push_error(
                        "required-after-optional",
                        child_path(&properties_path, prop_name),
                        format!(
                            "{owner} required prop \"{prop_name}\" must come before optional props."
                        ),
                    );
                }
                if !effective_required {
                    seen_optional = true;
                }
            }
        } else if !required_names.is_empty() {
            for (index, required_name) in &required_names {
                self.push_error(
                    "invalid-schema",
                    index_pointer(&required_path, *index),
                    format!(
                        "{owner} lists required prop \"{required_name}\" without a properties object."
                    ),
                );
            }
        }
    }

    fn validate_function_section(
        &mut self,
        functions_map: Option<&Map<String, Value>>,
        defs: Option<&Map<String, Value>>,
        component_names: &HashSet<String>,
        action_names: &HashSet<String>,
    ) {
        let schema_names: Vec<String> = functions_map
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        let schema_set: HashSet<&str> = schema_names.iter().map(String::as_str).collect();
        for (name, _) in self.spec.functions() {
            if !schema_set.contains(name) {
                self.push_error(
                    "invalid-schema",
                    child_path("/functions", name),
                    format!("Function \"{name}\" is not defined in schema.functions."),
                );
            }
        }
        for name in &schema_names {
            if self.spec.function(name).is_none() {
                self.push_error(
                    "invalid-schema",
                    child_path("/functions", name),
                    format!("Function \"{name}\" from schema.functions is missing from functions."),
                );
            }
        }
        let Some(functions) = functions_map else {
            return;
        };
        for (name, entry) in functions {
            let path = child_path("/schema/functions", name);
            let Some(entry_obj) = entry.as_object() else {
                self.push_error(
                    "invalid-schema",
                    path,
                    format!("schema.functions.{name} must be an object schema."),
                );
                continue;
            };
            if let Some(description) = entry_obj.get("description") {
                if !description.is_string() {
                    self.push_error(
                        "invalid-schema",
                        child_path(&path, "description"),
                        format!("schema.functions.{name} description must be a string."),
                    );
                }
            }
            self.validate_params_section(
                entry_obj,
                &path,
                &format!("function \"{name}\" params"),
                defs,
                component_names,
                action_names,
            );
            match entry_obj.get("returns") {
                Some(Value::Object(_)) => {
                    let returns = entry_obj.get("returns").expect("checked above");
                    let returns_path = child_path(&path, "returns");
                    self.walk_schema_refs(
                        returns,
                        &returns_path,
                        defs,
                        component_names,
                        action_names,
                    );
                }
                Some(_) => self.push_error(
                    "invalid-schema",
                    child_path(&path, "returns"),
                    format!("schema.functions.{name} returns must be an object schema."),
                ),
                None => self.push_error(
                    "invalid-schema",
                    child_path(&path, "returns"),
                    format!("schema.functions.{name} returns is required."),
                ),
            }
        }
    }

    fn validate_action_section(
        &mut self,
        actions_map: Option<&Map<String, Value>>,
        defs: Option<&Map<String, Value>>,
        component_names: &HashSet<String>,
        action_names: &HashSet<String>,
    ) {
        let schema_names: Vec<String> = actions_map
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        let schema_set: HashSet<&str> = schema_names.iter().map(String::as_str).collect();
        for (name, _) in self.spec.actions() {
            if !schema_set.contains(name) {
                self.push_error(
                    "invalid-schema",
                    child_path("/actions", name),
                    format!("Action \"{name}\" is not defined in schema.actions."),
                );
            }
        }
        for name in &schema_names {
            if self.spec.action(name).is_none() {
                self.push_error(
                    "invalid-schema",
                    child_path("/actions", name),
                    format!("Action \"{name}\" from schema.actions is missing from actions."),
                );
            }
        }
        let Some(actions) = actions_map else {
            return;
        };
        for (name, entry) in actions {
            let path = child_path("/schema/actions", name);
            let Some(entry_obj) = entry.as_object() else {
                self.push_error(
                    "invalid-schema",
                    path,
                    format!("schema.actions.{name} must be an object schema."),
                );
                continue;
            };
            if let Some(description) = entry_obj.get("description") {
                if !description.is_string() {
                    self.push_error(
                        "invalid-schema",
                        child_path(&path, "description"),
                        format!("schema.actions.{name} description must be a string."),
                    );
                }
            }
            self.validate_params_section(
                entry_obj,
                &path,
                &format!("action \"{name}\" params"),
                defs,
                component_names,
                action_names,
            );
        }
    }

    fn validate_params_section(
        &mut self,
        entry_obj: &Map<String, Value>,
        owner_path: &str,
        owner: &str,
        defs: Option<&Map<String, Value>>,
        component_names: &HashSet<String>,
        action_names: &HashSet<String>,
    ) {
        let params_path = child_path(owner_path, "params");
        match entry_obj.get("params") {
            Some(Value::Object(params_obj)) => {
                self.validate_object_type(params_obj, &params_path, owner);
                self.validate_properties_and_required(params_obj, &params_path, owner);
                let params_value = entry_obj.get("params").expect("checked above");
                self.walk_schema_refs(
                    params_value,
                    &params_path,
                    defs,
                    component_names,
                    action_names,
                );
            }
            Some(_) => self.push_error(
                "invalid-schema",
                params_path,
                format!("{owner} must be an object schema."),
            ),
            None => self.push_error(
                "invalid-schema",
                params_path,
                format!("{owner} is required."),
            ),
        }
    }

    fn walk_schema_refs(
        &mut self,
        value: &Value,
        path: &str,
        defs: Option<&Map<String, Value>>,
        component_names: &HashSet<String>,
        action_names: &HashSet<String>,
    ) {
        let Some(object) = value.as_object() else {
            return;
        };

        if let Some(reference) = object.get("$ref") {
            let ref_path = child_path(path, "$ref");
            match reference.as_str() {
                Some(reference) => {
                    self.validate_ref(reference, &ref_path, defs, component_names, action_names)
                }
                None => self.push_error(
                    "invalid-schema",
                    ref_path,
                    "$ref must be a string.".to_owned(),
                ),
            }
        }

        for keyword in ["anyOf", "oneOf", "allOf"] {
            if let Some(value) = object.get(keyword) {
                let keyword_path = child_path(path, keyword);
                match value.as_array() {
                    Some(options) => {
                        if keyword == "anyOf" {
                            self.validate_restricted_any_of(options, &keyword_path, action_names);
                        }
                        for (index, option) in options.iter().enumerate() {
                            self.walk_schema_refs(
                                option,
                                &index_pointer(&keyword_path, index),
                                defs,
                                component_names,
                                action_names,
                            );
                        }
                    }
                    None => self.push_error(
                        "invalid-schema",
                        keyword_path,
                        format!("{keyword} must be an array of schemas."),
                    ),
                }
            }
        }

        for keyword in [
            "properties",
            "patternProperties",
            "dependentSchemas",
            "$defs",
            "definitions",
        ] {
            if let Some(Value::Object(map)) = object.get(keyword) {
                let keyword_path = child_path(path, keyword);
                for (name, subschema) in map {
                    self.walk_schema_refs(
                        subschema,
                        &child_path(&keyword_path, name),
                        defs,
                        component_names,
                        action_names,
                    );
                }
            }
        }

        for keyword in [
            "items",
            "additionalProperties",
            "not",
            "if",
            "then",
            "else",
            "contains",
            "propertyNames",
            "additionalItems",
            "unevaluatedProperties",
            "unevaluatedItems",
        ] {
            if let Some(subschema) = object.get(keyword) {
                let keyword_path = child_path(path, keyword);
                if let Some(items) = subschema.as_array() {
                    for (index, item) in items.iter().enumerate() {
                        self.walk_schema_refs(
                            item,
                            &index_pointer(&keyword_path, index),
                            defs,
                            component_names,
                            action_names,
                        );
                    }
                } else if subschema.is_object() {
                    self.walk_schema_refs(
                        subschema,
                        &keyword_path,
                        defs,
                        component_names,
                        action_names,
                    );
                }
            }
        }
    }

    fn validate_ref(
        &mut self,
        reference: &str,
        path: &str,
        defs: Option<&Map<String, Value>>,
        component_names: &HashSet<String>,
        action_names: &HashSet<String>,
    ) {
        let Some(name) = parse_ref_name(reference) else {
            self.push_error(
                "invalid-schema",
                path.to_owned(),
                format!("Unsupported $ref \"{reference}\"; expected \"#/$defs/<name>\"."),
            );
            return;
        };
        if let Some(defs) = defs {
            if !defs.contains_key(name) {
                self.push_error(
                    "invalid-schema",
                    path.to_owned(),
                    format!("Reference \"{reference}\" does not resolve to a schema in $defs."),
                );
                return;
            }
        }
        if !component_names.contains(name) && !action_names.contains(name) {
            self.push_error(
                "invalid-schema",
                path.to_owned(),
                format!(
                    "Reference \"{reference}\" must target a component or action, but \"{name}\" is neither."
                ),
            );
        }
    }

    fn validate_restricted_any_of(
        &mut self,
        options: &[Value],
        keyword_path: &str,
        action_names: &HashSet<String>,
    ) {
        let has_action_ref = options.iter().any(|option| {
            option
                .as_object()
                .and_then(|object| object.get("$ref"))
                .and_then(Value::as_str)
                .and_then(parse_ref_name)
                .is_some_and(|name| action_names.contains(name))
        });
        if !has_action_ref {
            return;
        }
        for (index, option) in options.iter().enumerate() {
            let is_action_ref = option
                .as_object()
                .and_then(|object| object.get("$ref"))
                .and_then(Value::as_str)
                .and_then(parse_ref_name)
                .is_some_and(|name| action_names.contains(name));
            if !is_action_ref {
                self.push_error(
                    "invalid-schema",
                    index_pointer(keyword_path, index),
                    "Restricted action slot members must be $refs to action names.".to_owned(),
                );
            }
        }
    }

    fn validate_binding_markers(&mut self) {
        for (name, entry) in self.spec.components() {
            let path = child_path("/components", name);
            let signature_path = child_path(&path, "signature");
            let schema_props = self.schema_component_props(name);
            self.validate_entry_bindings(entry, &signature_path, schema_props.as_ref());
        }
        for (name, entry) in self.spec.functions() {
            let path = child_path("/functions", name);
            let signature_path = child_path(&path, "signature");
            let schema_props = self.schema_call_props("functions", name);
            self.validate_entry_bindings(entry, &signature_path, schema_props.as_ref());
        }
        for (name, entry) in self.spec.actions() {
            let path = child_path("/actions", name);
            let signature_path = child_path(&path, "signature");
            let schema_props = self.schema_call_props("actions", name);
            self.validate_entry_bindings(entry, &signature_path, schema_props.as_ref());
        }
    }

    fn schema_component_props(&self, component: &str) -> Option<Vec<String>> {
        let schema = self.spec.schema().as_object()?;
        let defs = schema.get("$defs")?.as_object()?;
        let def = defs.get(component)?.as_object()?;
        let properties = def.get("properties")?.as_object()?;
        Some(properties.keys().cloned().collect())
    }

    fn schema_call_props(&self, section: &str, name: &str) -> Option<Vec<String>> {
        let schema = self.spec.schema().as_object()?;
        let entries = schema.get(section)?.as_object()?;
        let entry = entries.get(name)?.as_object()?;
        let params = entry.get("params")?.as_object()?;
        let properties = params.get("properties")?.as_object()?;
        Some(properties.keys().cloned().collect())
    }

    fn validate_entry_bindings(
        &mut self,
        entry: &LibraryEntry,
        signature_path: &str,
        schema_props: Option<&Vec<String>>,
    ) {
        match parse_binding_props(entry.signature()) {
            Ok(props) => {
                for prop in props {
                    let known =
                        schema_props.is_some_and(|names| names.iter().any(|name| name == &prop));
                    if !known {
                        self.push_error(
                            "invalid-schema",
                            signature_path.to_owned(),
                            format!("Signature marks unknown prop \"{prop}\" as $binding."),
                        );
                    }
                }
            }
            Err(message) => self.push_error(
                "invalid-schema",
                signature_path.to_owned(),
                message.to_owned(),
            ),
        }
    }
}

fn is_uppercase_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    match bytes.next() {
        Some(b'A'..=b'Z') => {}
        _ => return false,
    }
    bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn parse_ref_name(reference: &str) -> Option<&str> {
    let name = reference.strip_prefix("#/$defs/")?;
    if name.is_empty() || name.contains('/') {
        return None;
    }
    Some(name)
}

fn parse_binding_props(signature: &str) -> Result<Vec<String>, &'static str> {
    let Some(open_index) = signature.find('(') else {
        return if signature.contains("$binding<") {
            Err("Stored signature contains a $binding marker without a parameter list.")
        } else {
            Ok(Vec::new())
        };
    };
    let after_open = &signature[open_index + 1..];
    let params_text = match matching_close_paren(after_open) {
        Some(close_index) => &after_open[..close_index],
        None => after_open,
    };

    let mut props = Vec::new();
    for segment in split_parameters(params_text) {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        let bytes = segment.as_bytes();
        let first = bytes[0];
        let name_end = bytes
            .iter()
            .position(|byte| !(byte.is_ascii_alphanumeric() || *byte == b'_'))
            .unwrap_or(bytes.len());
        let name = &segment[..name_end];
        let has_ident = !name.is_empty() && (first.is_ascii_alphabetic() || first == b'_');
        let has_binding = segment_has_top_level_binding(segment);
        if !has_binding {
            if !has_ident && segment.contains("$binding<") {
                return Err("Stored signature contains a $binding marker without a prop name.");
            }
            continue;
        }
        if !has_ident {
            return Err("Stored signature contains a $binding marker without a prop name.");
        }
        if !props.iter().any(|prop| prop == name) {
            props.push(name.to_owned());
        }
    }
    Ok(props)
}

fn matching_close_paren(text: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (index, character) in text.char_indices() {
        if let Some(active) = quote {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == active {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_parameters(text: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut start = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    let mut angle = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for (index, character) in text.char_indices() {
        if let Some(active) = quote {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == active {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            '{' => brace += 1,
            '}' => brace = brace.saturating_sub(1),
            '<' => angle += 1,
            '>' => angle = angle.saturating_sub(1),
            ',' if paren == 0 && bracket == 0 && brace == 0 && angle == 0 => {
                segments.push(&text[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    if start <= text.len() {
        segments.push(&text[start..]);
    }
    segments
}

fn segment_has_top_level_binding(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    let mut angle = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(active) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == active {
                quote = None;
            }
            index += 1;
            continue;
        }
        match byte {
            b'"' | b'\'' => quote = Some(byte),
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            b'{' => brace += 1,
            b'}' => brace = brace.saturating_sub(1),
            b'<' => angle += 1,
            b'>' => angle = angle.saturating_sub(1),
            b'$' if paren == 0
                && bracket == 0
                && brace == 0
                && angle == 0
                && bytes[index..].starts_with(b"$binding<") =>
            {
                return true;
            }
            _ => {}
        }
        index += 1;
    }
    false
}

struct SignatureContext<'a> {
    component_names: &'a HashSet<String>,
    action_names: &'a HashSet<String>,
}

fn build_validated(spec: &LibrarySpec) -> ValidatedLibrary {
    let schema_obj = spec.schema().as_object();
    let component_names: HashSet<String> = schema_obj
        .and_then(|schema| schema.get("properties"))
        .and_then(Value::as_object)
        .map(|properties| properties.keys().cloned().collect())
        .unwrap_or_default();
    let mut action_names: HashSet<String> = SCHEMA_ACTION_NAMES
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    if let Some(actions) = schema_obj
        .and_then(|schema| schema.get("actions"))
        .and_then(Value::as_object)
    {
        action_names.extend(actions.keys().cloned());
    }
    let context = SignatureContext {
        component_names: &component_names,
        action_names: &action_names,
    };

    let defs = schema_obj
        .and_then(|schema| schema.get("$defs"))
        .and_then(Value::as_object);
    let mut components = Vec::new();
    for (name, entry) in spec.components() {
        let def_obj = defs
            .and_then(|defs| defs.get(name))
            .and_then(Value::as_object);
        let properties = def_obj
            .and_then(|def| def.get("properties"))
            .and_then(Value::as_object);
        let required = def_obj.and_then(|def| def.get("required"));
        let bindings = parse_binding_props(entry.signature()).unwrap_or_default();
        let (params_text, props) = derive_params(properties, required, &context, &bindings);
        let schema_description = def_obj
            .and_then(|def| def.get("description"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        components.push(ValidatedComponent {
            name: name.to_owned(),
            signature: format!("{name}({params_text})"),
            description: schema_description.or_else(|| entry.description().map(ToOwned::to_owned)),
            props,
        });
    }

    let schema_functions = schema_obj
        .and_then(|schema| schema.get("functions"))
        .and_then(Value::as_object);
    let mut functions = Vec::new();
    for (name, entry) in spec.functions() {
        let entry_obj = schema_functions
            .and_then(|functions| functions.get(name))
            .and_then(Value::as_object);
        let params_obj = entry_obj
            .and_then(|function| function.get("params"))
            .and_then(Value::as_object);
        let properties = params_obj
            .and_then(|params| params.get("properties"))
            .and_then(Value::as_object);
        let required = params_obj.and_then(|params| params.get("required"));
        let bindings = parse_binding_props(entry.signature()).unwrap_or_default();
        let (params_text, props) = derive_params(properties, required, &context, &bindings);
        let returns_schema = entry_obj
            .and_then(|function| function.get("returns"))
            .cloned()
            .unwrap_or(Value::Null);
        let returns_type = schema_type(&returns_schema, &context);
        let schema_description = entry_obj
            .and_then(|function| function.get("description"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        functions.push(ValidatedFunction {
            name: name.to_owned(),
            signature: format!("{name}({params_text}) → {returns_type}"),
            description: schema_description.or_else(|| entry.description().map(ToOwned::to_owned)),
            params: props,
            returns_type,
            returns_schema,
        });
    }

    let schema_actions = schema_obj
        .and_then(|schema| schema.get("actions"))
        .and_then(Value::as_object);
    let mut actions = Vec::new();
    for (name, entry) in spec.actions() {
        let entry_obj = schema_actions
            .and_then(|actions| actions.get(name))
            .and_then(Value::as_object);
        let params_obj = entry_obj
            .and_then(|action| action.get("params"))
            .and_then(Value::as_object);
        let properties = params_obj
            .and_then(|params| params.get("properties"))
            .and_then(Value::as_object);
        let required = params_obj.and_then(|params| params.get("required"));
        let bindings = parse_binding_props(entry.signature()).unwrap_or_default();
        let (params_text, props) = derive_params(properties, required, &context, &bindings);
        let schema_description = entry_obj
            .and_then(|action| action.get("description"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        actions.push(ValidatedAction {
            name: name.to_owned(),
            signature: format!("{name}({params_text})"),
            description: schema_description.or_else(|| entry.description().map(ToOwned::to_owned)),
            params: props,
        });
    }

    let component_groups = spec
        .component_groups()
        .map(|groups| {
            groups
                .iter()
                .map(|group| ValidatedComponentGroup {
                    name: group.name().to_owned(),
                    components: group.components().to_vec(),
                    notes: group.notes().map(<[String]>::to_vec),
                })
                .collect()
        })
        .unwrap_or_default();

    ValidatedLibrary {
        inner: Arc::new(ValidatedLibraryInner {
            id: spec.id().map(ToOwned::to_owned),
            version: spec.version().map(ToOwned::to_owned),
            root: spec.root().map(ToOwned::to_owned),
            components,
            functions,
            actions,
            component_groups,
        }),
    }
}

fn derive_params(
    properties: Option<&Map<String, Value>>,
    required_value: Option<&Value>,
    context: &SignatureContext<'_>,
    bindings: &[String],
) -> (String, Vec<ValidatedProp>) {
    let Some(properties) = properties else {
        return (String::new(), Vec::new());
    };
    let required_names: Vec<&str> = required_value
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();

    let mut rendered = Vec::with_capacity(properties.len());
    let mut props = Vec::with_capacity(properties.len());
    for (name, schema) in properties {
        let has_default = schema
            .as_object()
            .is_some_and(|object| object.contains_key("default"));
        let declared_required = required_names.contains(&name.as_str());
        let required = declared_required && !has_default;
        let binding = bindings.iter().any(|binding| binding == name);
        let base_type = schema_type(schema, context);
        let type_str = if binding {
            format!("$binding<{base_type}>")
        } else {
            base_type
        };
        rendered.push(format!(
            "{name}{}: {type_str}",
            if required { "" } else { "?" }
        ));
        let mut action_refs = Vec::new();
        collect_action_refs(schema, context, &mut action_refs);
        props.push(ValidatedProp {
            name: name.clone(),
            required,
            declared_required,
            has_default,
            binding,
            type_str,
            action_refs,
            schema: schema.clone(),
        });
    }
    (rendered.join(", "), props)
}

fn schema_type(schema: &Value, context: &SignatureContext<'_>) -> String {
    let Some(object) = schema.as_object() else {
        return "any".to_owned();
    };
    if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
        return match parse_ref_name(reference) {
            Some(name) => render_ref_name(name, context),
            None => "any".to_owned(),
        };
    }
    if let Some(Value::Array(values)) = object.get("enum") {
        if values.is_empty() {
            return "any".to_owned();
        }
        return values
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join(" | ");
    }
    if let Some(value) = object.get("const") {
        return value.to_string();
    }
    if let Some(Value::Array(options)) = object.get("anyOf") {
        if !options.is_empty() {
            return options
                .iter()
                .map(|option| schema_type(option, context))
                .collect::<Vec<_>>()
                .join(" | ");
        }
    }
    if let Some(Value::Array(options)) = object.get("oneOf") {
        if !options.is_empty() {
            return options
                .iter()
                .map(|option| schema_type(option, context))
                .collect::<Vec<_>>()
                .join(" | ");
        }
    }
    match object.get("type") {
        Some(Value::String(type_name)) => schema_type_name(type_name, object, context),
        Some(Value::Array(types)) => {
            let rendered: Vec<String> = types
                .iter()
                .filter_map(Value::as_str)
                .map(|type_name| schema_type_name(type_name, object, context))
                .collect();
            if rendered.is_empty() {
                "any".to_owned()
            } else {
                rendered.join(" | ")
            }
        }
        _ => {
            if object.get("properties").is_some_and(Value::is_object) {
                object_type(object, context)
            } else {
                "any".to_owned()
            }
        }
    }
}

fn schema_type_name(
    type_name: &str,
    object: &Map<String, Value>,
    context: &SignatureContext<'_>,
) -> String {
    match type_name {
        "string" => "string".to_owned(),
        "number" | "integer" => "number".to_owned(),
        "boolean" => "boolean".to_owned(),
        "array" => match object.get("items") {
            Some(items) if items.is_object() => {
                let inner = schema_type(items, context);
                if schema_is_union(items) {
                    format!("({inner})[]")
                } else {
                    format!("{inner}[]")
                }
            }
            Some(items) if items.is_array() => "any[]".to_owned(),
            _ => "any[]".to_owned(),
        },
        "object" => object_type(object, context),
        "null" => "null".to_owned(),
        _ => "any".to_owned(),
    }
}

fn object_type(object: &Map<String, Value>, context: &SignatureContext<'_>) -> String {
    let Some(properties) = object.get("properties").and_then(Value::as_object) else {
        return "{}".to_owned();
    };
    if properties.is_empty() {
        return "{}".to_owned();
    }
    let required_names: Vec<&str> = object
        .get("required")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let fields: Vec<String> = properties
        .iter()
        .map(|(name, schema)| {
            let has_default = schema
                .as_object()
                .is_some_and(|schema| schema.contains_key("default"));
            let required = required_names.contains(&name.as_str()) && !has_default;
            format!(
                "{name}{}: {}",
                if required { "" } else { "?" },
                schema_type(schema, context)
            )
        })
        .collect();
    format!("{{{}}}", fields.join(", "))
}

fn schema_is_union(schema: &Value) -> bool {
    let Some(object) = schema.as_object() else {
        return false;
    };
    for keyword in ["anyOf", "oneOf"] {
        if let Some(Value::Array(options)) = object.get(keyword) {
            if options.len() > 1 {
                return true;
            }
        }
    }
    if let Some(Value::Array(types)) = object.get("type") {
        if types.len() > 1 {
            return true;
        }
    }
    if let Some(Value::Array(values)) = object.get("enum") {
        if values.len() > 1 {
            return true;
        }
    }
    false
}

fn render_ref_name(name: &str, context: &SignatureContext<'_>) -> String {
    if context.component_names.contains(name) || name == "ActionExpression" {
        name.to_owned()
    } else if context.action_names.contains(name) {
        format!("@{name}")
    } else {
        name.to_owned()
    }
}

fn collect_action_refs(schema: &Value, context: &SignatureContext<'_>, output: &mut Vec<String>) {
    let Some(object) = schema.as_object() else {
        return;
    };
    if let Some(name) = object
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(parse_ref_name)
    {
        if context.action_names.contains(name) && !output.iter().any(|existing| existing == name) {
            output.push(name.to_owned());
        }
    }
    for keyword in ["anyOf", "oneOf", "allOf"] {
        if let Some(Value::Array(options)) = object.get(keyword) {
            for option in options {
                collect_action_refs(option, context, output);
            }
        }
    }
    if let Some(Value::Object(properties)) = object.get("properties") {
        for property in properties.values() {
            collect_action_refs(property, context, output);
        }
    }
    if let Some(items) = object.get("items") {
        if let Some(items_array) = items.as_array() {
            for item in items_array {
                collect_action_refs(item, context, output);
            }
        } else {
            collect_action_refs(items, context, output);
        }
    }
    if let Some(additional) = object.get("additionalProperties") {
        collect_action_refs(additional, context, output);
    }
}
