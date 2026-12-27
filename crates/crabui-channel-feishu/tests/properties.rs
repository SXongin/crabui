//! Deterministic property tests for untrusted Feishu channel inputs.
//!
//! All properties run through the public `crabui-channel-feishu` API with
//! offline, bounded generators and fixed case counts so normal tests remain
//! deterministic. They cover arbitrary callback JSON (with representative and
//! generated `FormSpec`s), arbitrary card JSON, arbitrary source programs and
//! chunks, streaming preview quietness, card validity/collision fallback, and
//! interaction no-ops preserving record and snapshot state.

#[allow(dead_code)]
mod common;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crabui_channel_feishu::{
    DiagnosticSource, FeishuCard, FeishuChannel, FeishuConfig, FormSpec, Interaction,
    MessageRecord, Object, Value, decode_card_action, validate_feishu,
};
use proptest::prelude::*;
use serde_json::{Map, Value as JsonValue, json};

fn channel() -> FeishuChannel {
    FeishuChannel::new(FeishuConfig::default()).expect("channel constructs")
}

fn render_source(source: &str) -> crabui_channel_feishu::RenderResult {
    channel().open_ready(&MessageRecord::new(source)).1
}

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

// --- JSON generation ------------------------------------------------------

fn json_key() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("action".to_owned()),
        Just("event".to_owned()),
        Just("value".to_owned()),
        Just("actionId".to_owned()),
        Just("form_value".to_owned()),
        Just("option".to_owned()),
        Just("input_value".to_owned()),
        Just("kind".to_owned()),
        Just("name".to_owned()),
        Just("tag".to_owned()),
        Just("title".to_owned()),
        Just("points".to_owned()),
        Just("team".to_owned()),
        Just("extra".to_owned()),
        Just("schema".to_owned()),
        Just("config".to_owned()),
        Just("header".to_owned()),
        Just("body".to_owned()),
        Just("elements".to_owned()),
        "[A-Za-z0-9_.$ -]{0,10}",
    ]
}

fn json_leaf() -> impl Strategy<Value = JsonValue> {
    prop_oneof![
        Just(JsonValue::Null),
        any::<bool>().prop_map(JsonValue::Bool),
        (-1_000_000i64..1_000_000).prop_map(|value| json!(value)),
        "[ -~]{0,24}".prop_map(JsonValue::String),
        proptest::collection::vec(any::<char>(), 0..16)
            .prop_map(|chars| JsonValue::String(chars.into_iter().collect())),
    ]
}

fn json_value() -> impl Strategy<Value = JsonValue> {
    json_leaf().prop_recursive(4, 64, 6, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..5).prop_map(JsonValue::Array),
            proptest::collection::vec((json_key(), inner), 0..5).prop_map(|entries| {
                let mut map = Map::new();
                for (key, value) in entries {
                    map.insert(key, value);
                }
                JsonValue::Object(map)
            }),
        ]
    })
}

// --- Callback properties --------------------------------------------------

fn representative_forms() -> &'static [FormSpec] {
    static FORMS: OnceLock<Vec<FormSpec>> = OnceLock::new();
    FORMS.get_or_init(|| {
        let source = r#"$title = ""
$points = 3
$team = "core"
$due = ""
root = Root([frm])
frm = Form("New task", "Create", [TextInput("Title", $title), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")]), DatePicker("Due", $due)])
"#;
        let result = render_source(source);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.forms.len(), 1);
        result.forms
    })
}

fn generated_form_case() -> impl Strategy<Value = (String, Vec<String>, Vec<(usize, JsonValue)>)> {
    (
        proptest::collection::vec((0u8..5, "[A-Za-z ]{0,6}"), 1..5),
        0usize..3,
        proptest::collection::vec((0usize..7, json_value()), 0..8),
    )
        .prop_map(|(fields, prefix_len, entries)| {
            let mut state_lines = String::from("$saved = \"no\"\n");
            let mut field_lines = Vec::new();
            let mut names = Vec::new();
            for (index, (kind, label)) in fields.iter().enumerate() {
                let name = format!("field{index}");
                let label_literal =
                    serde_json::to_string(label).expect("label serializes as a JSON string");
                let declaration = match kind {
                    2 => format!("${name} = 3\n"),
                    3 => format!("${name} = \"opt0\"\n"),
                    _ => format!("${name} = \"\"\n"),
                };
                state_lines.push_str(&declaration);
                let field = match kind {
                    0 => format!("TextInput({label_literal}, ${name})"),
                    1 => format!("TextArea({label_literal}, ${name})"),
                    2 => format!("NumberInput({label_literal}, ${name})"),
                    3 => format!(
                        "Select({label_literal}, ${name}, [Option(\"opt0\", \"Opt 0\"), Option(\"opt1\", \"Opt 1\")])"
                    ),
                    _ => format!("DatePicker({label_literal}, ${name})"),
                };
                field_lines.push(field);
                names.push(name);
            }
            let mut prefix_lines = String::new();
            let mut root_children = Vec::new();
            for index in 0..prefix_len {
                prefix_lines.push_str(&format!(
                    "p{index} = Section(\"prefix {index}\")\n"
                ));
                root_children.push(format!("p{index}"));
            }
            root_children.push("frm".to_owned());
            let source = format!(
                "{state_lines}{prefix_lines}frm = Form(\"Form\", \"Submit\", [{}], Action([@Set($saved, \"yes\")]))\nroot = Root([{}])\n",
                field_lines.join(", "),
                root_children.join(", ")
            );
            (source, names, entries)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]
    #[test]
    fn arbitrary_callback_json_decodes_totally_and_deterministically(payload in json_value()) {
        let forms = representative_forms();
        let first = decode_card_action(&payload, forms);
        let second = decode_card_action(&payload, forms);
        prop_assert_eq!(&first, &second);
        if let Err(error) = first {
            prop_assert!(!error.code().is_empty());
            prop_assert!(!error.message().is_empty());
            prop_assert_eq!(error.to_string(), format!("{}: {}", error.code(), error.message()));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn arbitrary_form_callbacks_against_generated_forms_succeed_deterministically_or_error(
        (source, names, entries) in generated_form_case()
    ) {
        let result = render_source(&source);
        prop_assert!(!result.forms.is_empty(), "generated form should render: {:?}", result.diagnostics);
        let form = &result.forms[0];
        let form_id = form.instance_path().as_str().to_owned();
        let mut form_value = Map::new();
        for (index, value) in entries {
            if index < names.len() {
                form_value.insert(names[index].clone(), value);
            } else if index == names.len() {
                form_value.insert("unknown".to_owned(), value);
            } else if !names.is_empty() {
                form_value.insert(format!("${}", names[0]), value);
            }
        }
        let payload = json!({
            "event": {
                "action": {
                    "name": form_id,
                    "form_value": form_value
                }
            }
        });
        let forms = &result.forms;
        let first = decode_card_action(&payload, forms);
        let second = decode_card_action(&payload, forms);
        prop_assert_eq!(&first, &second);
        if let Ok(interaction) = first {
            prop_assert_eq!(interaction.action_id.as_deref(), Some(form_id.as_str()));
            prop_assert_eq!(interaction.value, None);
            let patch = interaction.patch.expect("form callback always carries a patch");
            for key in patch.keys() {
                prop_assert!(
                    names.iter().any(|name| name == key),
                    "unexpected patch key {key} in {patch:?}"
                );
                prop_assert!(!key.starts_with('$'));
            }
        }
    }
}

// --- Card JSON validation properties --------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]
    #[test]
    fn arbitrary_card_json_validates_totally_and_deterministically(value in json_value()) {
        let first_card = FeishuCard::from_json(value.clone());
        let second_card = FeishuCard::from_json(value);
        let first = validate_feishu(&first_card);
        let second = validate_feishu(&second_card);
        prop_assert_eq!(&first, &second);

        let first_text = first_card.fallback_text();
        let second_text = second_card.fallback_text();
        prop_assert_eq!(first_text, second_text);
        prop_assert!(!first_text.is_empty());
        prop_assert!(first_text.chars().count() <= 200);
        prop_assert!(serde_json::to_string(&first_card).is_ok());

        if let Err(errors) = first {
            prop_assert!(!errors.is_empty());
            prop_assert_eq!(errors.len(), errors.issues().len());
            prop_assert_eq!(errors.len(), errors.iter().count());
            prop_assert_eq!(errors.to_string(), second.unwrap_err().to_string());
        }
    }
}

// --- Source/chunk and program properties ----------------------------------

fn source_chunk() -> impl Strategy<Value = String> {
    prop_oneof![
        "[ -~\\n]{0,60}",
        proptest::collection::vec(any::<char>(), 0..40)
            .prop_map(|chars| chars.into_iter().collect()),
        Just("root = Root([s])\n".to_owned()),
        Just("s = Section(\"hello\")\n".to_owned()),
        Just("h = Header(\"Title\")\n".to_owned()),
        Just("x = 1\n".to_owned()),
        Just("root = Root([h, s, x])\n".to_owned()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn arbitrary_source_chunks_render_deterministically_and_streaming_is_quiet(
        chunks in proptest::collection::vec(source_chunk(), 0..6)
    ) {
        let channel = channel();
        let (mut first, initial_first) = channel.open_streaming();
        let (mut second, initial_second) = channel.open_streaming();
        prop_assert_eq!(initial_first.card.as_json(), initial_second.card.as_json());
        prop_assert!(initial_first.effects.is_empty());
        prop_assert!(initial_first.events.is_empty());

        for chunk in &chunks {
            let left = first.push_source(chunk);
            let right = second.push_source(chunk);
            prop_assert_eq!(left.card.as_json(), right.card.as_json());
            prop_assert_eq!(&left.record, &right.record);
            prop_assert_eq!(&left.effects, &right.effects);
            prop_assert_eq!(&left.events, &right.events);
            prop_assert!(left.effects.is_empty());
            prop_assert!(left.events.is_empty());
        }

        let left_finished = first.finish_source();
        let right_finished = second.finish_source();
        prop_assert_eq!(left_finished.card.as_json(), right_finished.card.as_json());
        prop_assert_eq!(&left_finished.record, &right_finished.record);
        prop_assert_eq!(&left_finished.effects, &right_finished.effects);
        prop_assert_eq!(&left_finished.events, &right_finished.events);

        let source = chunks.concat();
        let ready_left = render_source(&source);
        let ready_right = render_source(&source);
        prop_assert_eq!(ready_left.card.as_json(), ready_right.card.as_json());
        prop_assert_eq!(ready_left.record, ready_right.record);
        prop_assert_eq!(ready_left.effects, ready_right.effects);
        prop_assert_eq!(ready_left.events, ready_right.events);
    }
}

fn program_strategy() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        (
            0u8..16,
            0usize..5,
            "[A-Za-z0-9 _.-]{0,12}",
            any::<bool>(),
            0usize..3,
        ),
        0..10,
    )
    .prop_map(|components| build_program(&components))
}

fn build_program(components: &[(u8, usize, String, bool, usize)]) -> String {
    let mut declarations: BTreeMap<String, String> = BTreeMap::new();
    let mut lines = Vec::new();
    let mut root_children = Vec::new();
    let mut tables = 0usize;
    let mut charts = 0usize;
    for (index, (kind, param, text, flag, extra)) in components.iter().enumerate() {
        let name = format!("c{index}");
        let label = serde_json::to_string(text).expect("text serializes as JSON string");
        let string_var = format!("v{}", param % 3);
        let number_var = format!("n{}", extra % 2);
        let line = match kind {
            0 => format!("{name} = Header({label})"),
            1 => format!("{name} = Section({label})"),
            2 => format!("{name} = Markdown({label})"),
            3 => format!("{name} = Context({label})"),
            4 => format!("{name} = Fields([Field(\"One\", {label}), Field(\"Two\", {label})])"),
            5 => format!("{name} = Divider()"),
            6 => format!("{name} = Quote({label})"),
            7 => format!("{name} = Code({label}, \"rust\")"),
            8 => format!("{name} = List([{label}, {label}], {flag})"),
            9 if tables < 2 => {
                tables += 1;
                format!("{name} = Table([\"H1\", \"H2\"], [[{label}, {label}]])")
            }
            10 if charts < 2 => {
                charts += 1;
                let chart_type = ["bar", "line", "area", "pie"][param % 4];
                format!("{name} = Chart(\"{chart_type}\", [\"A\", \"B\"], [1, 2], {label})")
            }
            11 => format!("{name} = Image(\"https://example.com/{index}.png\", {label})"),
            12 => {
                let button = format!("btn{index}");
                let action = if *flag {
                    declarations
                        .entry("count".to_owned())
                        .or_insert_with(|| "0".to_owned());
                    "Action([@Set($count, $count + 1)])".to_owned()
                } else {
                    "Action([@ToAssistant(\"done\")])".to_owned()
                };
                lines.push(format!("{button} = Button({label}, {action})"));
                format!(
                    "{name} = Actions([{button}, LinkButton(\"Docs\", \"https://example.com\")])"
                )
            }
            13 => match param % 4 {
                0 => {
                    declarations
                        .entry(string_var.clone())
                        .or_insert_with(|| "\"\"".to_owned());
                    format!("{name} = TextInput({label}, ${string_var})")
                }
                1 => {
                    declarations
                        .entry(number_var.clone())
                        .or_insert_with(|| "3".to_owned());
                    format!("{name} = NumberInput({label}, ${number_var})")
                }
                2 => {
                    declarations
                        .entry(string_var.clone())
                        .or_insert_with(|| "\"a\"".to_owned());
                    format!(
                        "{name} = Select({label}, ${string_var}, [Option(\"a\", \"A\"), Option(\"b\", \"B\")])"
                    )
                }
                _ => {
                    declarations
                        .entry(string_var.clone())
                        .or_insert_with(|| "\"\"".to_owned());
                    format!("{name} = DatePicker({label}, ${string_var})")
                }
            },
            14 => {
                declarations
                    .entry("saved".to_owned())
                    .or_insert_with(|| "\"\"".to_owned());
                declarations
                    .entry(string_var.clone())
                    .or_insert_with(|| "\"\"".to_owned());
                declarations
                    .entry(number_var.clone())
                    .or_insert_with(|| "3".to_owned());
                let select_var = format!("v{}", extra % 3);
                declarations
                    .entry(select_var.clone())
                    .or_insert_with(|| "\"a\"".to_owned());
                format!(
                    "{name} = Form({label}, \"Submit\", [TextInput(\"Text\", ${string_var}), NumberInput(\"Number\", ${number_var}), Select(\"Pick\", ${select_var}, [Option(\"a\", \"A\")])], Action([@Set($saved, \"yes\")]))"
                )
            }
            _ => continue,
        };
        lines.push(line);
        root_children.push(name);
    }
    let declarations = declarations
        .into_iter()
        .map(|(name, default)| format!("${name} = {default}"))
        .collect::<Vec<_>>()
        .join("\n");
    let root = format!("root = Root([{}])", root_children.join(", "));
    if declarations.is_empty() {
        format!("{}\n{root}\n", lines.join("\n"))
    } else {
        format!("{declarations}\n{}\n{root}\n", lines.join("\n"))
    }
}

fn assert_card_valid_or_collision(result: &crabui_channel_feishu::RenderResult) {
    let collision = result
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code() == "render-error");
    if collision {
        assert_eq!(result.card.fallback_text(), "…");
        assert_eq!(
            result.card.as_json()["body"]["elements"],
            json!([{"tag": "markdown", "content": "…"}])
        );
    } else {
        validate_feishu(&result.card).unwrap_or_else(|errors| {
            panic!(
                "card failed validation: {errors}\n{:?}",
                result.card.as_json()
            )
        });
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn arbitrary_programs_render_deterministically_and_validate_unless_collision(
        source in program_strategy()
    ) {
        let channel = channel();
        let (_, left) = channel.open_ready(&MessageRecord::new(&source));
        let (_, right) = channel.open_ready(&MessageRecord::new(&source));
        prop_assert_eq!(left.card.as_json(), right.card.as_json());
        prop_assert_eq!(&left.record, &right.record);
        prop_assert_eq!(&left.effects, &right.effects);
        prop_assert_eq!(&left.events, &right.events);
        prop_assert_eq!(&left.diagnostics, &right.diagnostics);
        assert_card_valid_or_collision(&left);

        // Streaming the same source in two chunks stays quiet and finishes at
        // the same deterministic card.
        let mut boundaries = source.char_indices().map(|(index, _)| index).collect::<Vec<_>>();
        boundaries.push(source.len());
        let cut = boundaries[boundaries.len() / 2];
        let (head, tail) = source.split_at(cut);
        let (mut session, _) = channel.open_streaming();
        for chunk in [head, tail] {
            let preview = session.push_source(chunk);
            prop_assert!(preview.effects.is_empty());
            prop_assert!(preview.events.is_empty());
            assert_card_valid_or_collision(&preview);
        }
        let finished = session.finish_source();
        prop_assert_eq!(finished.card.as_json(), left.card.as_json());
        prop_assert_eq!(finished.record, left.record);
        prop_assert_eq!(finished.effects, left.effects);
        prop_assert_eq!(finished.events, left.events);
    }
}

// --- Interaction no-op properties -----------------------------------------

const INTERACTION_SOURCE: &str = r#"$count = 0
$title = ""
$name = ""
root = Root([label, input, actions, frm])
label = Section("Count: " + $count)
input = TextInput("Title", $title)
actions = Actions([inc])
inc = Button("+1", Action([@Set($count, $count + 1)]))
frm = Form("Task", "Save", [TextInput("Name", $name)])
"#;

fn maybe_action_id() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        Just(Some(String::new())),
        Just(Some("root.children[0]".to_owned())),
        Just(Some("root.children[1]".to_owned())),
        Just(Some("root.children[2].items[0]".to_owned())),
        Just(Some("root.children[3]".to_owned())),
        Just(Some("missing.target".to_owned())),
        "[A-Za-z0-9_.\\[\\]]{0,24}".prop_map(Some),
    ]
}

fn core_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-10_000i64..10_000).prop_map(|value| Value::from_f64(value as f64)),
        "[A-Za-z0-9 _.-]{0,12}".prop_map(|text| string(&text)),
    ]
}

fn maybe_value() -> impl Strategy<Value = Option<Value>> {
    prop_oneof![Just(None), core_value().prop_map(Some)]
}

fn object_patch() -> impl Strategy<Value = Object> {
    proptest::collection::vec(("[A-Za-z$_-]{0,8}", core_value()), 0..4).prop_map(|entries| {
        let mut object = Object::new();
        for (key, value) in entries {
            object.insert(key, value);
        }
        object
    })
}

fn maybe_patch() -> impl Strategy<Value = Option<Object>> {
    prop_oneof![Just(None), object_patch().prop_map(Some)]
}

fn malformed_interaction() -> impl Strategy<Value = Interaction> {
    prop_oneof![
        (maybe_value(), maybe_patch()).prop_map(|(value, patch)| Interaction {
            action_id: None,
            value,
            patch,
        }),
        (maybe_value(), maybe_patch()).prop_map(|(value, patch)| Interaction {
            action_id: Some(String::new()),
            value,
            patch,
        }),
        (maybe_action_id(), maybe_value(), object_patch()).prop_map(|(action_id, value, patch)| {
            Interaction {
                action_id: Some(
                    action_id.unwrap_or_else(|| "root.children[2].items[0]".to_owned()),
                ),
                value: Some(value.unwrap_or(Value::Null)),
                patch: Some(patch),
            }
        }),
        object_patch().prop_map(|patch| Interaction {
            action_id: Some("root.children[0]".to_owned()),
            value: None,
            patch: Some(patch),
        }),
        Just(Interaction {
            action_id: Some("root.children[1]".to_owned()),
            value: None,
            patch: None,
        }),
        maybe_value().prop_map(|value| Interaction {
            action_id: Some("missing.target".to_owned()),
            value,
            patch: None,
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]
    #[test]
    fn arbitrary_interactions_are_deterministic_and_noops_keep_record_state(
        action_id in maybe_action_id(),
        value in maybe_value(),
        patch in maybe_patch(),
    ) {
        let channel = channel();
        let (mut first, opened) = channel.open_ready(&MessageRecord::new(INTERACTION_SOURCE));
        let (mut second, _) = channel.open_ready(&MessageRecord::new(INTERACTION_SOURCE));
        let before_snapshot = first.snapshot().clone();
        let before_record = first.record();
        let before_forms = opened.forms.clone();
        let interaction = Interaction { action_id, value, patch };

        let result = first.apply_interaction(interaction.clone());
        let repeat = second.apply_interaction(interaction);
        prop_assert_eq!(result.card.as_json(), repeat.card.as_json());
        prop_assert_eq!(&result.record, &repeat.record);
        prop_assert_eq!(&result.effects, &repeat.effects);
        prop_assert_eq!(&result.events, &repeat.events);

        if first.snapshot() == &before_snapshot {
            prop_assert_eq!(result.card, opened.card);
            prop_assert_eq!(&result.record, &before_record);
            prop_assert_eq!(&result.record.state, &before_record.state);
            prop_assert!(result.effects.is_empty());
            prop_assert!(result.events.is_empty());
            prop_assert_eq!(result.forms, before_forms);
            prop_assert_eq!(first.record(), before_record);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]
    #[test]
    fn malformed_interactions_leave_record_and_snapshot_unchanged(
        interaction in malformed_interaction()
    ) {
        let channel = channel();
        let (mut session, opened) = channel.open_ready(&MessageRecord::new(INTERACTION_SOURCE));
        let before_snapshot = session.snapshot().clone();
        let before_record = session.record();
        let before_forms = opened.forms.clone();

        let result = session.apply_interaction(interaction);
        prop_assert_eq!(result.card, opened.card);
        prop_assert_eq!(&result.record, &before_record);
        prop_assert_eq!(&result.record.state, &before_record.state);
        prop_assert!(result.effects.is_empty());
        prop_assert!(result.events.is_empty());
        prop_assert_eq!(&result.forms, &before_forms);
        let has_runtime_error = result.diagnostics.iter().any(|diagnostic| {
            diagnostic.source() == DiagnosticSource::Runtime
                && diagnostic.code() == "runtime-error"
        });
        prop_assert!(has_runtime_error);
        prop_assert_eq!(session.snapshot(), &before_snapshot);
        prop_assert_eq!(session.record(), before_record);
        prop_assert_eq!(session.snapshot().revision(), before_snapshot.revision());
        prop_assert_eq!(session.snapshot().state(), before_snapshot.state());
        prop_assert_eq!(
            session.snapshot().diagnostics(),
            before_snapshot.diagnostics()
        );
    }
}
