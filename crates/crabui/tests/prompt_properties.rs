//! Property tests for deterministic prompt generation over valid libraries
//! and arbitrary prompt options.

use crabui::library::LibrarySpec;
use crabui::prompt::{PromptOptions, ToolDescriptor, generate_system_prompt};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

fn text_chunk() -> impl Strategy<Value = String> {
    any::<String>().prop_map(|value| {
        value
            .chars()
            .filter(|character| !character.is_control())
            .take(8)
            .collect()
    })
}

fn small_text() -> impl Strategy<Value = String> {
    prop_oneof![
        text_chunk(),
        (text_chunk(), text_chunk()).prop_map(|(first, second)| format!("{first}\n{second}")),
        (text_chunk(), text_chunk()).prop_map(|(first, second)| format!("{first}\r\n\t{second}")),
        (text_chunk(), text_chunk())
            .prop_map(|(first, second)| format!("{first}\u{2028}{second}\u{000B}")),
    ]
}

#[derive(Debug, Clone)]
struct PropData {
    kind: u8,
    required: bool,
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
    schema_description: Option<String>,
    stored_description: Option<String>,
}

#[derive(Debug, Clone)]
struct GroupData {
    members: Vec<usize>,
    notes: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
struct SpecData {
    id: Option<String>,
    version: Option<String>,
    root_index: Option<usize>,
    components: Vec<ComponentData>,
    functions: Vec<CallData>,
    actions: Vec<CallData>,
    groups: Vec<GroupData>,
}

fn prop_data_strategy() -> impl Strategy<Value = PropData> {
    (0u8..7, any::<bool>(), any::<bool>()).prop_map(|(kind, required, binding)| PropData {
        kind,
        required,
        binding: binding && matches!(kind, 0 | 1),
    })
}

fn component_data_strategy() -> impl Strategy<Value = ComponentData> {
    (
        prop::collection::vec(prop_data_strategy(), 0..3),
        prop::option::of(small_text()),
        prop::option::of(small_text()),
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
        prop::option::of(small_text()),
        prop::option::of(small_text()),
    )
        .prop_map(|(schema_description, stored_description)| CallData {
            schema_description,
            stored_description,
        })
}

fn group_data_strategy() -> impl Strategy<Value = GroupData> {
    (
        prop::collection::vec(any::<usize>(), 0..3),
        prop::option::of(prop::collection::vec(small_text(), 0..2)),
    )
        .prop_map(|(members, notes)| GroupData { members, notes })
}

fn spec_data_strategy() -> impl Strategy<Value = SpecData> {
    (
        prop::option::of(small_text()),
        prop::option::of(small_text()),
        prop::option::of(any::<usize>()),
        prop::collection::vec(component_data_strategy(), 1..4),
        prop::collection::vec(call_data_strategy(), 0..2),
        prop::collection::vec(call_data_strategy(), 0..2),
        prop::collection::vec(group_data_strategy(), 0..3),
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

fn prop_schema(kind: u8) -> Value {
    match kind {
        0 => json!({"type": "string"}),
        1 => json!({"type": "number"}),
        2 => json!({"type": "boolean"}),
        3 => json!({"type": "string", "enum": ["alpha", "beta"]}),
        4 => json!({"type": "array", "items": {"type": "string"}}),
        5 => json!({
            "type": "object",
            "properties": {
                "enabled": {"type": "boolean"},
                "label": {"type": "string"}
            },
            "required": ["enabled"]
        }),
        _ => json!({"$ref": "#/$defs/ActionExpression"}),
    }
}

fn insert_optional_string(map: &mut Map<String, Value>, key: &str, value: Option<String>) {
    if let Some(value) = value {
        map.insert(key.to_owned(), Value::String(value));
    }
}

fn build_params() -> Value {
    json!({
        "type": "object",
        "properties": {"p0": {"type": "string"}},
        "required": ["p0"]
    })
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
        props.sort_by_key(|prop| !prop.required);
        let mut properties = Map::new();
        let mut required = Vec::new();
        let mut stale_signature = Vec::new();
        for (prop_index, prop) in props.into_iter().enumerate() {
            let prop_name = format!("p{prop_index}");
            if prop.required {
                required.push(Value::String(prop_name.clone()));
            }
            properties.insert(prop_name.clone(), prop_schema(prop.kind));
            let stale_type = if prop.binding {
                "$binding<number>"
            } else {
                "string"
            };
            stale_signature.push(format!("{prop_name}: {stale_type}"));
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
            Value::String(format!(
                "{}({})",
                component_names[component_index],
                stale_signature.join(", ")
            )),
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
        let mut entry = Map::new();
        insert_optional_string(&mut entry, "description", function.schema_description);
        entry.insert("params".to_owned(), build_params());
        entry.insert("returns".to_owned(), json!({"type": "string"}));
        schema_functions.insert(name.clone(), Value::Object(entry));

        let mut stored = Map::new();
        stored.insert("signature".to_owned(), Value::String(format!("{name}()")));
        insert_optional_string(&mut stored, "description", function.stored_description);
        functions.insert(name, Value::Object(stored));
    }

    let mut schema_actions = Map::new();
    let mut actions = Map::new();
    for (index, action) in data.actions.into_iter().enumerate() {
        let name = format!("Act{index}");
        let mut entry = Map::new();
        insert_optional_string(&mut entry, "description", action.schema_description);
        entry.insert("params".to_owned(), build_params());
        schema_actions.insert(name.clone(), Value::Object(entry));

        let mut stored = Map::new();
        stored.insert("signature".to_owned(), Value::String(format!("{name}()")));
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
        let groups: Vec<Value> = data
            .groups
            .into_iter()
            .enumerate()
            .map(|(group_index, group)| {
                let mut object = Map::new();
                object.insert(
                    "name".to_owned(),
                    Value::String(format!("Group{group_index}")),
                );
                let members: Vec<Value> = group
                    .members
                    .into_iter()
                    .map(|index| Value::String(component_names[index % component_count].clone()))
                    .collect();
                object.insert("components".to_owned(), Value::Array(members));
                if let Some(notes) = group.notes {
                    object.insert(
                        "notes".to_owned(),
                        Value::Array(notes.into_iter().map(Value::String).collect()),
                    );
                }
                Value::Object(object)
            })
            .collect();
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

#[derive(Debug, Clone)]
struct ToolData {
    name: String,
    description: Option<String>,
    detailed: bool,
}

fn tool_data_strategy() -> impl Strategy<Value = ToolData> {
    (
        "[a-z][a-z0-9_]{0,8}",
        prop::option::of(small_text()),
        any::<bool>(),
    )
        .prop_map(|(name, description, detailed)| ToolData {
            name,
            description,
            detailed,
        })
}

fn options_strategy() -> impl Strategy<Value = PromptOptions> {
    (
        prop_oneof![Just(None), Just(Some(true)), Just(Some(false))],
        prop_oneof![Just(None), Just(Some(true)), Just(Some(false))],
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        prop::option::of(small_text()),
        prop::collection::vec(small_text(), 0..2),
        prop::collection::vec(small_text(), 0..2),
        prop::collection::vec(small_text(), 0..2),
        prop::collection::vec(tool_data_strategy(), 0..2),
    )
        .prop_map(
            |(
                tool_calls,
                bindings,
                builtin_functions,
                edit_mode,
                inline_mode,
                preamble,
                examples,
                tool_examples,
                additional_rules,
                tools,
            )| {
                let mut options = PromptOptions::default()
                    .tool_calls(tool_calls)
                    .bindings(bindings)
                    .builtin_functions(builtin_functions)
                    .edit_mode(edit_mode)
                    .inline_mode(inline_mode)
                    .examples(examples)
                    .tool_examples(tool_examples)
                    .additional_rules(additional_rules)
                    .tools(tools.into_iter().map(|tool| {
                        if tool.detailed {
                            let mut descriptor =
                                ToolDescriptor::new(tool.name).input_schema(json!({
                                    "type": "object",
                                    "properties": {"query": {"type": "string"}},
                                    "required": ["query"]
                                }));
                            if let Some(description) = tool.description {
                                descriptor = descriptor.description(description);
                            }
                            descriptor
                        } else {
                            ToolDescriptor::new(tool.name)
                        }
                    }));
                if let Some(preamble) = preamble {
                    options = options.preamble(preamble);
                }
                options
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_libraries_and_options_produce_deterministic_prompts(
        data in spec_data_strategy(),
        options in options_strategy(),
    ) {
        let value = build_valid_spec(data);
        let spec = LibrarySpec::from_json_value(value).expect("generated spec shape must parse");
        let library = spec.validate().expect("generated spec must validate");
        let first = generate_system_prompt(&library, &options);
        let second = generate_system_prompt(&library, &options);
        prop_assert_eq!(&first, &second);
        prop_assert!(!first.is_empty());
        prop_assert!(first.contains("## Syntax Rules"));
        prop_assert!(first.contains("## Component Signatures"));
    }

    #[test]
    fn arbitrary_option_texts_never_panic_and_stay_deterministic(
        preamble in small_text(),
        examples in prop::collection::vec(small_text(), 0..3),
        tool_examples in prop::collection::vec(small_text(), 0..3),
        rules in prop::collection::vec(small_text(), 0..3),
        edit_mode in any::<bool>(),
        inline_mode in any::<bool>(),
    ) {
        let spec = LibrarySpec::from_json_str(
            include_str!("../../../tests/fixtures/openui/1.0/library.json")
        ).expect("vendored library parses");
        let library = spec.validate().expect("vendored library validates");
        let options = PromptOptions::default()
            .tool_calls(true)
            .bindings(true)
            .builtin_functions(true)
            .edit_mode(edit_mode)
            .inline_mode(inline_mode)
            .preamble(preamble)
            .examples(examples)
            .tool_examples(tool_examples)
            .additional_rules(rules);
        let first = generate_system_prompt(&library, &options);
        let second = generate_system_prompt(&library, &options);
        prop_assert_eq!(first, second);
    }
}
