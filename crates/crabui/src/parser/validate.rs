//! Library-aware schema helpers for component validation and diagnostics.

use crate::library::{ValidatedLibrary, ValidatedProp};
use crate::limits::Limits;
use crate::validation::pattern_matches_text;
use crate::value::Value as OpenValue;

use super::evaluated::Node;

pub(super) fn signature_hint(name: &str, props: &[ValidatedProp]) -> String {
    let rendered: Vec<String> = props
        .iter()
        .map(|prop| {
            if prop.declared_required {
                format!("{}*", prop.name)
            } else {
                prop.name.clone()
            }
        })
        .collect();
    format!(
        "Signature: {name}({}). * marks required",
        rendered.join(", ")
    )
}

pub(super) fn available_components_hint(library: &ValidatedLibrary) -> String {
    let names: Vec<&str> = library
        .components()
        .iter()
        .map(|component| component.name.as_str())
        .collect();
    format!("Available components: {}", names.join(", "))
}

pub(super) fn prop_default(prop: &ValidatedProp) -> Option<Node> {
    let default = prop.schema.as_object()?.get("default")?.clone();
    OpenValue::try_from(default).ok().map(Node::Value)
}

/// Whether a schema leaf is an enum/const check (which defers while streaming).
pub(super) fn schema_is_enum_restricted(schema: &serde_json::Value) -> bool {
    let Some(object) = schema.as_object() else {
        return false;
    };
    if object.contains_key("enum") || object.contains_key("const") {
        return true;
    }
    for keyword in ["anyOf", "oneOf"] {
        if let Some(serde_json::Value::Array(options)) = object.get(keyword) {
            if options.iter().any(schema_is_enum_restricted) {
                return true;
            }
        }
    }
    false
}

pub(super) fn schema_matches(
    library: &ValidatedLibrary,
    schema: &serde_json::Value,
    node: &Node,
) -> bool {
    schema_matches_with_slots(library, schema, node, true)
}

fn schema_matches_with_slots(
    library: &ValidatedLibrary,
    schema: &serde_json::Value,
    node: &Node,
    broad_component_slots: bool,
) -> bool {
    let Some(object) = schema.as_object() else {
        return true;
    };

    if let Some(serde_json::Value::Array(options)) = object.get("oneOf") {
        let matches = options
            .iter()
            .filter(|option| schema_matches_with_slots(library, option, node, false))
            .count();
        if matches != 1 {
            return false;
        }
    }

    if broad_component_slots && is_component_only_slot(library, schema) {
        return matches!(node, Node::Component(_));
    }

    if let Some(serde_json::Value::Array(values)) = object.get("enum") {
        if !values.iter().any(|value| node_matches_json(node, value)) {
            return false;
        }
    }
    if let Some(constant) = object.get("const") {
        if !node_matches_json(node, constant) {
            return false;
        }
    }
    if let Some(serde_json::Value::Array(options)) = object.get("anyOf") {
        if !options
            .iter()
            .any(|option| schema_matches_with_slots(library, option, node, broad_component_slots))
        {
            return false;
        }
    }
    if let Some(serde_json::Value::String(reference)) = object.get("$ref") {
        if !reference_matches(library, reference, node) {
            return false;
        }
    }
    if let Some(type_value) = object.get("type") {
        if !type_matches(object, type_value, node) {
            return false;
        }
    }
    object_node_matches_schema(library, object, node)
}

fn is_component_only_slot(library: &ValidatedLibrary, schema: &serde_json::Value) -> bool {
    let Some(object) = schema.as_object() else {
        return false;
    };
    if !slot_has_only_metadata_siblings(object) {
        return false;
    }
    let structural_keywords = ["$ref", "anyOf", "oneOf"]
        .iter()
        .filter(|keyword| object.contains_key(**keyword))
        .count();
    if structural_keywords != 1 {
        return false;
    }
    if let Some(serde_json::Value::String(reference)) = object.get("$ref") {
        if let Some(name) = reference.strip_prefix("#/$defs/") {
            return library.component(name).is_some();
        }
        return false;
    }
    for keyword in ["anyOf", "oneOf"] {
        if let Some(serde_json::Value::Array(options)) = object.get(keyword) {
            return !options.is_empty()
                && options
                    .iter()
                    .all(|option| is_component_only_slot(library, option));
        }
    }
    false
}

fn slot_has_only_metadata_siblings(object: &serde_json::Map<String, serde_json::Value>) -> bool {
    object.keys().all(|keyword| {
        matches!(
            keyword.as_str(),
            "$ref"
                | "anyOf"
                | "oneOf"
                | "description"
                | "title"
                | "default"
                | "$comment"
                | "examples"
                | "deprecated"
                | "readOnly"
                | "writeOnly"
        )
    })
}

fn reference_matches(library: &ValidatedLibrary, reference: &str, node: &Node) -> bool {
    let Some(name) = reference.strip_prefix("#/$defs/") else {
        return true;
    };
    if library.component(name).is_some() {
        return matches!(node, Node::Component(component) if component.component() == name);
    }
    if name == "ActionExpression" || library.action(name).is_some() {
        return match node {
            Node::Action(_) => true,
            Node::Array(items) if name == "ActionExpression" => {
                items.iter().all(|item| matches!(item, Node::Action(_)))
            }
            Node::Value(OpenValue::Object(_)) if name == "ActionExpression" => true,
            _ => false,
        };
    }
    true
}

fn type_matches(
    schema_object: &serde_json::Map<String, serde_json::Value>,
    type_value: &serde_json::Value,
    node: &Node,
) -> bool {
    match type_value {
        serde_json::Value::String(type_name) => type_name_matches(schema_object, type_name, node),
        serde_json::Value::Array(types) => types.iter().any(|type_name| {
            type_name
                .as_str()
                .is_some_and(|type_name| type_name_matches(schema_object, type_name, node))
        }),
        _ => true,
    }
}

fn type_name_matches(
    schema_object: &serde_json::Map<String, serde_json::Value>,
    type_name: &str,
    node: &Node,
) -> bool {
    match type_name {
        "string" => matches!(node, Node::Value(OpenValue::String(_)) | Node::Binding(_)),
        "number" => matches!(node, Node::Value(OpenValue::Number(_))),
        "integer" => matches!(
            node,
            Node::Value(OpenValue::Number(number)) if number.as_f64().fract() == 0.0
        ),
        "boolean" => matches!(node, Node::Value(OpenValue::Bool(_))),
        "null" => matches!(node, Node::Value(OpenValue::Null)),
        "array" => matches!(node, Node::Array(_) | Node::Value(OpenValue::Array(_))),
        "object" => {
            let is_object = matches!(node, Node::Value(OpenValue::Object(_)) | Node::Object(_));
            if !is_object {
                return false;
            }
            if let Some(required) = schema_object.get("required").and_then(|v| v.as_array()) {
                return required
                    .iter()
                    .filter_map(|v| v.as_str())
                    .all(|name| object_has_key(node, name));
            }
            true
        }
        _ => true,
    }
}

fn object_has_key(node: &Node, key: &str) -> bool {
    match node {
        Node::Value(OpenValue::Object(object)) => object.contains_key(key),
        Node::Object(entries) => entries.iter().any(|(entry_key, _)| entry_key == key),
        _ => false,
    }
}

fn object_node_matches_schema(
    library: &ValidatedLibrary,
    schema_object: &serde_json::Map<String, serde_json::Value>,
    node: &Node,
) -> bool {
    match node {
        Node::Value(OpenValue::Object(map)) => {
            if !object_node_constraints_match(schema_object, node, map.len()) {
                return false;
            }
            let properties = schema_object
                .get("properties")
                .and_then(serde_json::Value::as_object);
            if let Some(properties) = properties {
                for (key, property_schema) in properties {
                    if let Some(value) = map.get(key) {
                        if !value_matches_schema(library, property_schema, value) {
                            return false;
                        }
                    }
                }
            }
            additional_properties_match_plain(library, schema_object, map)
        }
        Node::Object(entries) => {
            if !object_node_constraints_match(schema_object, node, entries.len()) {
                return false;
            }
            let properties = schema_object
                .get("properties")
                .and_then(serde_json::Value::as_object);
            if let Some(properties) = properties {
                for (key, property_schema) in properties {
                    if let Some((_, value)) = entries.iter().find(|(entry_key, _)| entry_key == key)
                    {
                        if !node_matches_schema_strict(library, property_schema, value) {
                            return false;
                        }
                    }
                }
            }
            additional_properties_match_nodes(library, schema_object, entries)
        }
        _ => true,
    }
}

fn object_node_constraints_match(
    schema_object: &serde_json::Map<String, serde_json::Value>,
    node: &Node,
    len: usize,
) -> bool {
    if let Some(required) = schema_object
        .get("required")
        .and_then(serde_json::Value::as_array)
    {
        if !required
            .iter()
            .filter_map(serde_json::Value::as_str)
            .all(|name| object_has_key(node, name))
        {
            return false;
        }
    }
    if let Some(min_properties) = schema_object
        .get("minProperties")
        .and_then(serde_json::Value::as_u64)
    {
        if len < min_properties as usize {
            return false;
        }
    }
    if let Some(max_properties) = schema_object
        .get("maxProperties")
        .and_then(serde_json::Value::as_u64)
    {
        if len > max_properties as usize {
            return false;
        }
    }
    true
}

fn additional_properties_match_plain(
    library: &ValidatedLibrary,
    schema_object: &serde_json::Map<String, serde_json::Value>,
    map: &crate::value::Object,
) -> bool {
    let Some(additional) = schema_object.get("additionalProperties") else {
        return true;
    };
    let properties = schema_object
        .get("properties")
        .and_then(serde_json::Value::as_object);
    if additional == &serde_json::Value::Bool(false) {
        if let Some(properties) = properties {
            return map.keys().all(|key| properties.contains_key(key));
        }
        return map.is_empty();
    }
    if additional.is_object() {
        for (key, value) in map.iter() {
            if !properties.is_some_and(|properties| properties.contains_key(key))
                && !value_matches_schema(library, additional, value)
            {
                return false;
            }
        }
    }
    true
}

fn additional_properties_match_nodes(
    library: &ValidatedLibrary,
    schema_object: &serde_json::Map<String, serde_json::Value>,
    entries: &[(String, Node)],
) -> bool {
    let Some(additional) = schema_object.get("additionalProperties") else {
        return true;
    };
    let properties = schema_object
        .get("properties")
        .and_then(serde_json::Value::as_object);
    if additional == &serde_json::Value::Bool(false) {
        if let Some(properties) = properties {
            return entries.iter().all(|(key, _)| properties.contains_key(key));
        }
        return entries.is_empty();
    }
    if additional.is_object() {
        for (key, value) in entries {
            if !properties.is_some_and(|properties| properties.contains_key(key))
                && !node_matches_schema_strict(library, additional, value)
            {
                return false;
            }
        }
    }
    true
}

fn node_matches_schema_strict(
    library: &ValidatedLibrary,
    schema: &serde_json::Value,
    node: &Node,
) -> bool {
    match node {
        Node::Value(value) => value_matches_schema(library, schema, value),
        Node::Array(_) => {
            if !schema_matches_with_slots(library, schema, node, true) {
                return false;
            }
            let Some(object) = schema.as_object() else {
                return true;
            };
            node_array_matches_schema(library, object, node)
        }
        _ => schema_matches_with_slots(library, schema, node, true),
    }
}

fn node_array_matches_schema(
    library: &ValidatedLibrary,
    object: &serde_json::Map<String, serde_json::Value>,
    node: &Node,
) -> bool {
    let Node::Array(items) = node else {
        return true;
    };
    if let Some(items_schema) = object.get("items") {
        if items_schema.is_object() {
            if !items
                .iter()
                .all(|item| node_matches_schema_strict(library, items_schema, item))
            {
                return false;
            }
        } else if let Some(tuple) = items_schema.as_array() {
            if !items.iter().enumerate().all(|(index, item)| {
                tuple
                    .get(index)
                    .is_none_or(|schema| node_matches_schema_strict(library, schema, item))
            }) {
                return false;
            }
            if tuple.len() < items.len() {
                match object.get("additionalItems") {
                    Some(serde_json::Value::Bool(false)) => return false,
                    Some(additional)
                        if additional.is_object()
                            && !items[tuple.len()..].iter().all(|item| {
                                node_matches_schema_strict(library, additional, item)
                            }) =>
                    {
                        return false;
                    }
                    _ => {}
                }
            }
        }
    }
    if let Some(min_items) = object.get("minItems").and_then(serde_json::Value::as_u64) {
        if items.len() < min_items as usize {
            return false;
        }
    }
    if let Some(max_items) = object.get("maxItems").and_then(serde_json::Value::as_u64) {
        if items.len() > max_items as usize {
            return false;
        }
    }
    true
}

fn node_matches_json(node: &Node, expected: &serde_json::Value) -> bool {
    let Some(value) = node.to_plain_value() else {
        return false;
    };
    let actual = serde_json::Value::from(&value);
    actual == *expected
}

/// Strictly checks a plain value against a schema, including array items and
/// object properties when those subschemas are present.
///
/// Every applicable schema keyword is checked conjunctively: item validation
/// does not skip length constraints, and object property checks do not skip
/// `required` or additional-property constraints.
pub(super) fn value_matches_schema(
    library: &ValidatedLibrary,
    schema: &serde_json::Value,
    value: &OpenValue,
) -> bool {
    if !schema_matches(library, schema, &Node::Value(value.clone())) {
        return false;
    }
    let Some(object) = schema.as_object() else {
        return true;
    };
    if let Some(serde_json::Value::Array(options)) = object.get("anyOf") {
        if !options
            .iter()
            .any(|option| value_matches_schema(library, option, value))
        {
            return false;
        }
    }
    if let Some(serde_json::Value::Array(options)) = object.get("oneOf") {
        let matches = options
            .iter()
            .filter(|option| value_matches_schema(library, option, value))
            .count();
        if matches != 1 {
            return false;
        }
    }
    if let Some(serde_json::Value::Array(options)) = object.get("allOf") {
        if !options
            .iter()
            .all(|option| value_matches_schema(library, option, value))
        {
            return false;
        }
    }
    match value {
        OpenValue::String(text) => string_value_matches_schema(object, text),
        OpenValue::Number(number) => number_value_matches_schema(object, number.as_f64()),
        OpenValue::Array(items) => array_value_matches_schema(library, object, items),
        OpenValue::Object(map) => object_value_matches_schema(library, object, map),
        _ => true,
    }
}

fn string_value_matches_schema(
    object: &serde_json::Map<String, serde_json::Value>,
    text: &str,
) -> bool {
    let length = text.chars().count();
    if let Some(min_length) = object.get("minLength").and_then(serde_json::Value::as_u64) {
        if length < min_length as usize {
            return false;
        }
    }
    if let Some(max_length) = object.get("maxLength").and_then(serde_json::Value::as_u64) {
        if length > max_length as usize {
            return false;
        }
    }
    if let Some(pattern) = object.get("pattern").and_then(serde_json::Value::as_str) {
        if !pattern_matches_text(text, pattern, &Limits::default()) {
            return false;
        }
    }
    true
}

fn number_value_matches_schema(
    object: &serde_json::Map<String, serde_json::Value>,
    value: f64,
) -> bool {
    if let Some(minimum) = object.get("minimum").and_then(serde_json::Value::as_f64) {
        if value < minimum {
            return false;
        }
    }
    if let Some(maximum) = object.get("maximum").and_then(serde_json::Value::as_f64) {
        if value > maximum {
            return false;
        }
    }
    if let Some(exclusive_minimum) = object
        .get("exclusiveMinimum")
        .and_then(serde_json::Value::as_f64)
    {
        if value <= exclusive_minimum {
            return false;
        }
    }
    if let Some(exclusive_maximum) = object
        .get("exclusiveMaximum")
        .and_then(serde_json::Value::as_f64)
    {
        if value >= exclusive_maximum {
            return false;
        }
    }
    if let Some(multiple) = object.get("multipleOf").and_then(serde_json::Value::as_f64) {
        if multiple > 0.0 && !is_multiple_of(value, multiple) {
            return false;
        }
    }
    true
}

fn is_multiple_of(value: f64, divisor: f64) -> bool {
    if !value.is_finite() || !divisor.is_finite() {
        return false;
    }
    let quotient = value / divisor;
    if !quotient.is_finite() {
        return false;
    }
    let nearest = quotient.round();
    (quotient - nearest).abs() <= f64::EPSILON * nearest.abs().max(1.0) * 4.0
}

fn array_value_matches_schema(
    library: &ValidatedLibrary,
    object: &serde_json::Map<String, serde_json::Value>,
    items: &[OpenValue],
) -> bool {
    if let Some(items_schema) = object.get("items") {
        if items_schema.is_object() {
            if !items
                .iter()
                .all(|item| value_matches_schema(library, items_schema, item))
            {
                return false;
            }
        } else if let Some(tuple) = items_schema.as_array() {
            if !items.iter().enumerate().all(|(index, item)| {
                tuple
                    .get(index)
                    .is_none_or(|schema| value_matches_schema(library, schema, item))
            }) {
                return false;
            }
            if tuple.len() < items.len() {
                match object.get("additionalItems") {
                    Some(serde_json::Value::Bool(false)) => return false,
                    Some(additional)
                        if additional.is_object()
                            && !items[tuple.len()..]
                                .iter()
                                .all(|item| value_matches_schema(library, additional, item)) =>
                    {
                        return false;
                    }
                    _ => {}
                }
            }
        }
    }
    if let Some(min_items) = object.get("minItems").and_then(serde_json::Value::as_u64) {
        if items.len() < min_items as usize {
            return false;
        }
    }
    if let Some(max_items) = object.get("maxItems").and_then(serde_json::Value::as_u64) {
        if items.len() > max_items as usize {
            return false;
        }
    }
    true
}

fn object_value_matches_schema(
    library: &ValidatedLibrary,
    object: &serde_json::Map<String, serde_json::Value>,
    map: &crate::value::Object,
) -> bool {
    if let Some(required) = object.get("required").and_then(serde_json::Value::as_array) {
        if !required
            .iter()
            .filter_map(serde_json::Value::as_str)
            .all(|name| map.contains_key(name))
        {
            return false;
        }
    }
    if let Some(min_properties) = object
        .get("minProperties")
        .and_then(serde_json::Value::as_u64)
    {
        if map.len() < min_properties as usize {
            return false;
        }
    }
    if let Some(max_properties) = object
        .get("maxProperties")
        .and_then(serde_json::Value::as_u64)
    {
        if map.len() > max_properties as usize {
            return false;
        }
    }
    if let Some(properties) = object
        .get("properties")
        .and_then(serde_json::Value::as_object)
    {
        for (key, property_schema) in properties {
            if let Some(property_value) = map.get(key) {
                if !value_matches_schema(library, property_schema, property_value) {
                    return false;
                }
            }
        }
    }
    if let Some(additional) = object.get("additionalProperties") {
        if additional == &serde_json::Value::Bool(false) {
            if let Some(properties) = object
                .get("properties")
                .and_then(serde_json::Value::as_object)
            {
                if map.keys().any(|key| !properties.contains_key(key)) {
                    return false;
                }
            } else if !map.is_empty() {
                return false;
            }
        } else if additional.is_object() {
            let properties = object
                .get("properties")
                .and_then(serde_json::Value::as_object);
            for (key, property_value) in map.iter() {
                if !properties.is_some_and(|properties| properties.contains_key(key))
                    && !value_matches_schema(library, additional, property_value)
                {
                    return false;
                }
            }
        }
    }
    true
}
