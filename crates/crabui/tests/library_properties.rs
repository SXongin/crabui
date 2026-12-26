//! Property tests for lossless `LibrarySpec` parsing and validation.

use crabui::library::LibrarySpec;
use proptest::prelude::*;
use serde_json::{Map, Value, json};

fn small_string() -> impl Strategy<Value = String> {
    any::<String>().prop_map(|value| {
        value
            .chars()
            .filter(|character| !character.is_control())
            .take(16)
            .collect()
    })
}

fn arbitrary_json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-1000i64..1000).prop_map(|number| Value::Number(number.into())),
        small_string().prop_map(Value::String),
    ];
    leaf.prop_recursive(4, 64, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            prop::collection::vec((small_string(), inner.clone()), 0..4).prop_map(|entries| {
                let mut object = Map::new();
                for (key, value) in entries {
                    object.insert(key, value);
                }
                Value::Object(object)
            }),
        ]
    })
}

fn prop_schema_strategy() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(json!({"type": "string"})),
        Just(json!({"type": "number"})),
        Just(json!({"type": "boolean"})),
        Just(json!({"type": "string", "enum": ["alpha", "beta"]})),
        Just(json!({"type": "array", "items": {"type": "string"}})),
        Just(json!({
            "type": "object",
            "properties": {"field": {"type": "string"}, "note": {"type": "number"}},
            "required": ["field"]
        })),
        Just(json!({"$ref": "#/$defs/ActionExpression"})),
    ]
}

#[derive(Debug, Clone)]
struct PropData {
    schema: Value,
    declared_required: bool,
    has_default: bool,
    binding: bool,
}

#[derive(Debug, Clone)]
struct ComponentData {
    props: Vec<PropData>,
    schema_description: Option<String>,
    stored_description: Option<String>,
}

#[derive(Debug, Clone)]
struct CallData {
    params: Vec<PropData>,
    schema_description: Option<String>,
    stored_description: Option<String>,
}

#[derive(Debug, Clone)]
struct SpecData {
    id: Option<String>,
    version: Option<String>,
    root_index: Option<usize>,
    components: Vec<ComponentData>,
    functions: Vec<CallData>,
    actions: Vec<CallData>,
    groups: Vec<(Vec<usize>, Option<Vec<String>>)>,
}

fn prop_data_strategy() -> impl Strategy<Value = PropData> {
    (
        prop_schema_strategy(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(schema, declared_required, has_default, binding)| PropData {
                schema,
                declared_required,
                has_default,
                binding,
            },
        )
}

fn component_data_strategy() -> impl Strategy<Value = ComponentData> {
    (
        prop::collection::vec(prop_data_strategy(), 0..4),
        prop::option::of(small_string()),
        prop::option::of(small_string()),
    )
        .prop_map(
            |(props, schema_description, stored_description)| ComponentData {
                props,
                schema_description,
                stored_description,
            },
        )
}

fn call_data_strategy() -> impl Strategy<Value = CallData> {
    (
        prop::collection::vec(prop_data_strategy(), 0..3),
        prop::option::of(small_string()),
        prop::option::of(small_string()),
    )
        .prop_map(
            |(params, schema_description, stored_description)| CallData {
                params,
                schema_description,
                stored_description,
            },
        )
}

fn spec_data_strategy() -> impl Strategy<Value = SpecData> {
    (
        prop::option::of(small_string()),
        prop::option::of(small_string()),
        prop::option::of(any::<usize>()),
        prop::collection::vec(component_data_strategy(), 1..4),
        prop::collection::vec(call_data_strategy(), 0..3),
        prop::collection::vec(call_data_strategy(), 0..3),
        prop::collection::vec(
            (
                prop::collection::vec(any::<usize>(), 0..3),
                prop::option::of(prop::collection::vec(small_string(), 0..2)),
            ),
            0..3,
        ),
    )
        .prop_map(
            |(id, version, root_index, components, functions, actions, groups)| SpecData {
                id,
                version,
                root_index,
                components,
                functions,
                actions,
                groups,
            },
        )
}

fn insert_optional_string(map: &mut Map<String, Value>, key: &str, value: Option<String>) {
    if let Some(value) = value {
        map.insert(key.to_owned(), Value::String(value));
    }
}

fn build_params(mut props: Vec<PropData>) -> (Value, String) {
    props.sort_by_key(|prop| !(prop.declared_required && !prop.has_default));
    let mut properties = Map::new();
    let mut required = Vec::new();
    let mut signature_parts = Vec::new();
    for (index, mut prop) in props.into_iter().enumerate() {
        let name = format!("p{index}");
        if prop.declared_required && !prop.has_default {
            required.push(Value::String(name.clone()));
        }
        if prop.has_default {
            if let Some(schema) = prop.schema.as_object_mut() {
                schema.insert("default".to_owned(), Value::String("d".to_owned()));
            }
        }
        properties.insert(name.clone(), prop.schema);
        signature_parts.push(format!("{name}: number"));
    }
    let mut params = Map::new();
    params.insert("type".to_owned(), Value::String("object".to_owned()));
    params.insert("properties".to_owned(), Value::Object(properties));
    if !required.is_empty() {
        params.insert("required".to_owned(), Value::Array(required));
    }
    (Value::Object(params), signature_parts.join(", "))
}

fn build_valid_spec(data: SpecData) -> Value {
    let component_count = data.components.len();
    let component_names: Vec<String> = (0..component_count)
        .map(|index| format!("Comp{index}"))
        .collect();

    let mut schema_properties = Map::new();
    let mut defs = Map::new();
    let mut components = Map::new();

    for (component_index, component) in data.components.into_iter().enumerate() {
        let name = &component_names[component_index];
        schema_properties.insert(name.clone(), json!({"$ref": format!("#/$defs/{name}")}));

        let mut props = component.props;
        props.sort_by_key(|prop| !(prop.declared_required && !prop.has_default));
        let mut properties = Map::new();
        let mut required = Vec::new();
        let mut signature_parts = Vec::new();
        for (prop_index, mut prop) in props.into_iter().enumerate() {
            let prop_name = format!("p{prop_index}");
            if prop.declared_required && !prop.has_default {
                required.push(Value::String(prop_name.clone()));
            }
            if prop.has_default {
                if let Some(schema) = prop.schema.as_object_mut() {
                    schema.insert("default".to_owned(), Value::String("d".to_owned()));
                }
            }
            properties.insert(prop_name.clone(), prop.schema);
            let stale_type = if prop.binding {
                "$binding<number>".to_owned()
            } else {
                "number".to_owned()
            };
            signature_parts.push(format!("{prop_name}: {stale_type}"));
        }

        let mut def = Map::new();
        def.insert("type".to_owned(), Value::String("object".to_owned()));
        insert_optional_string(&mut def, "description", component.schema_description);
        def.insert("properties".to_owned(), Value::Object(properties));
        if !required.is_empty() {
            def.insert("required".to_owned(), Value::Array(required));
        }
        defs.insert(name.clone(), Value::Object(def));

        let mut entry = Map::new();
        entry.insert(
            "signature".to_owned(),
            Value::String(format!("{name}({})", signature_parts.join(", "))),
        );
        insert_optional_string(&mut entry, "description", component.stored_description);
        components.insert(name.clone(), Value::Object(entry));
    }

    defs.insert(
        "ActionExpression".to_owned(),
        json!({
            "anyOf": [
                {
                    "type": "object",
                    "properties": {"type": {"type": "string"}},
                    "required": ["type"]
                }
            ]
        }),
    );

    let mut schema_functions = Map::new();
    let mut functions = Map::new();
    for (index, function) in data.functions.into_iter().enumerate() {
        let name = format!("Fn{index}");
        let (params, params_signature) = build_params(function.params);
        let mut entry = Map::new();
        insert_optional_string(&mut entry, "description", function.schema_description);
        entry.insert("params".to_owned(), params);
        entry.insert("returns".to_owned(), json!({"type": "string"}));
        schema_functions.insert(name.clone(), Value::Object(entry));

        let mut stored = Map::new();
        stored.insert(
            "signature".to_owned(),
            Value::String(format!("{name}({params_signature}) → string")),
        );
        insert_optional_string(&mut stored, "description", function.stored_description);
        functions.insert(name, Value::Object(stored));
    }

    let mut schema_actions = Map::new();
    let mut actions = Map::new();
    for (index, action) in data.actions.into_iter().enumerate() {
        let name = format!("Act{index}");
        let (params, params_signature) = build_params(action.params);
        let mut entry = Map::new();
        insert_optional_string(&mut entry, "description", action.schema_description);
        entry.insert("params".to_owned(), params);
        schema_actions.insert(name.clone(), Value::Object(entry));

        let mut stored = Map::new();
        stored.insert(
            "signature".to_owned(),
            Value::String(format!("{name}({params_signature})")),
        );
        insert_optional_string(&mut stored, "description", action.stored_description);
        actions.insert(name, Value::Object(stored));
    }

    let mut schema = Map::new();
    schema.insert("properties".to_owned(), Value::Object(schema_properties));
    schema.insert("$defs".to_owned(), Value::Object(defs));
    if !schema_functions.is_empty() {
        schema.insert("functions".to_owned(), Value::Object(schema_functions));
    }
    if !schema_actions.is_empty() {
        schema.insert("actions".to_owned(), Value::Object(schema_actions));
    }

    let mut spec = Map::new();
    insert_optional_string(&mut spec, "id", data.id);
    insert_optional_string(&mut spec, "version", data.version);
    if let Some(root_index) = data.root_index {
        spec.insert(
            "root".to_owned(),
            Value::String(component_names[root_index % component_count].clone()),
        );
    }
    spec.insert("schema".to_owned(), Value::Object(schema));
    spec.insert("components".to_owned(), Value::Object(components));
    if !data.groups.is_empty() {
        let mut groups = Vec::new();
        for (group_index, (indices, notes)) in data.groups.into_iter().enumerate() {
            let mut group = Map::new();
            group.insert(
                "name".to_owned(),
                Value::String(format!("Group{group_index}")),
            );
            let members: Vec<Value> = indices
                .into_iter()
                .map(|index| Value::String(component_names[index % component_count].clone()))
                .collect();
            group.insert("components".to_owned(), Value::Array(members));
            if let Some(notes) = notes {
                group.insert(
                    "notes".to_owned(),
                    Value::Array(notes.into_iter().map(Value::String).collect()),
                );
            }
            groups.push(Value::Object(group));
        }
        spec.insert("componentGroups".to_owned(), Value::Array(groups));
    }
    if !functions.is_empty() {
        spec.insert("functions".to_owned(), Value::Object(functions));
    }
    if !actions.is_empty() {
        spec.insert("actions".to_owned(), Value::Object(actions));
    }
    Value::Object(spec)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn arbitrary_json_values_never_panic_and_are_deterministic(value in arbitrary_json_value()) {
        let first = LibrarySpec::from_json_value(value.clone());
        let second = LibrarySpec::from_json_value(value);
        match (first, second) {
            (Ok(spec), Ok(other)) => {
                prop_assert_eq!(&spec, &other);
                let validated = spec.validate();
                let validated_again = spec.validate();
                match (validated, validated_again) {
                    (Ok(library), Ok(other)) => {
                        prop_assert_eq!(library.id(), other.id());
                        prop_assert_eq!(library.version(), other.version());
                        prop_assert_eq!(library.root(), other.root());
                    }
                    (Err(errors), Err(other)) => {
                        prop_assert_eq!(&errors, &other);
                        prop_assert_eq!(format!("{errors}"), format!("{other}"));
                    }
                    _ => prop_assert!(false, "validation result changed between calls"),
                }
                let serialized = serde_json::to_string(&spec);
                prop_assert!(serialized.is_ok());
            }
            (Err(errors), Err(other)) => {
                prop_assert_eq!(&errors, &other);
                prop_assert_eq!(format!("{errors}"), format!("{other}"));
                let debug = format!("{:?}", errors);
                prop_assert!(!debug.is_empty());
            }
            _ => prop_assert!(false, "parsing result changed between calls"),
        }
    }

    #[test]
    fn arbitrary_json_strings_never_panic(input in any::<String>()) {
        let first = LibrarySpec::from_json_str(&input);
        let second = LibrarySpec::from_json_str(&input);
        match (first, second) {
            (Ok(spec), Ok(other)) => prop_assert_eq!(spec, other),
            (Err(errors), Err(other)) => prop_assert_eq!(errors, other),
            _ => prop_assert!(false, "parsing result changed between calls"),
        }
    }

    #[test]
    fn valid_generated_specs_validate_deterministically(data in spec_data_strategy()) {
        let value = build_valid_spec(data);
        let compact = serde_json::to_string(&value).expect("serialize generated value");
        let spec = LibrarySpec::from_json_value(value.clone()).expect("valid spec shape");
        prop_assert_eq!(
            serde_json::to_string(&spec).expect("serialize spec"),
            compact.clone()
        );
        prop_assert_eq!(
            LibrarySpec::from_json_str(&compact).expect("serialized spec re-parses"),
            spec.clone()
        );

        let validated = spec.validate().expect("generated valid spec must validate");
        let again = spec.validate().expect("repeat validation must succeed");
        prop_assert_eq!(validated.id(), again.id());
        prop_assert_eq!(validated.version(), again.version());
        prop_assert_eq!(validated.root(), again.root());

        let component_names: Vec<String> = value["schema"]["properties"]
            .as_object()
            .expect("schema properties")
            .keys()
            .cloned()
            .collect();
        for name in component_names {
            let signature = validated.component_signature(&name);
            prop_assert!(signature.is_some(), "missing signature for {name}");
            prop_assert_eq!(signature, again.component_signature(&name));
        }
        let function_names: Vec<String> = value["schema"]
            .get("functions")
            .and_then(Value::as_object)
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        for name in function_names {
            let signature = validated.function_signature(&name);
            prop_assert!(signature.is_some(), "missing signature for {name}");
            prop_assert_eq!(signature, again.function_signature(&name));
        }
        let action_names: Vec<String> = value["schema"]
            .get("actions")
            .and_then(Value::as_object)
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        for name in action_names {
            let signature = validated.action_signature(&name);
            prop_assert!(signature.is_some(), "missing signature for {name}");
            prop_assert_eq!(signature, again.action_signature(&name));
        }
    }
}
