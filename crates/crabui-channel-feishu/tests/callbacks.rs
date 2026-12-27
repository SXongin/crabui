//! Public-API tests for strict Feishu callback decoding.

#[allow(dead_code)]
mod common;

use common::read_golden;
use crabui_channel_feishu::{
    CallbackError, FeishuChannel, FeishuConfig, FormSpec, Interaction, MessageRecord, Number,
    Object, Value, decode_card_action,
};
use serde_json::{Value as JsonValue, json};

fn number(value: f64) -> Value {
    Value::Number(Number::new(value).expect("finite"))
}

fn decode(payload: JsonValue, forms: &[FormSpec]) -> Result<Interaction, CallbackError> {
    decode_card_action(&payload, forms)
}

fn decode_no_forms(payload: JsonValue) -> Result<Interaction, CallbackError> {
    decode(payload, &[])
}

fn decode_fixture(name: &str, forms: &[FormSpec]) -> Result<Interaction, CallbackError> {
    let payload: JsonValue =
        serde_json::from_str(&read_golden(name)).expect("callback fixture is valid JSON");
    decode(payload, forms)
}

fn assert_error(payload: JsonValue, code: &str, message: &str) {
    let error = decode_no_forms(payload).expect_err("malformed callback must fail");
    assert_eq!(error.code(), code);
    assert_eq!(error.message(), message);
    assert_eq!(error.to_string(), format!("{code}: {message}"));
}

const FORM_SOURCE: &str = r#"$title = ""
$desc = ""
$points = 3
$team = "core"
$due = ""
root = Root([frm])
frm = Form("New task", "Create", [TextInput("Title", $title), TextArea("Description", $desc), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")]), DatePicker("Due", $due)])
"#;

fn channel_forms() -> Vec<FormSpec> {
    let channel = FeishuChannel::new(FeishuConfig::default()).expect("channel constructs");
    let (_, result) = channel.open_ready(&MessageRecord::new(FORM_SOURCE));
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(result.forms.len(), 1);
    result.forms
}

fn form_path(forms: &[FormSpec]) -> String {
    forms[0].instance_path().as_str().to_owned()
}

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn patch(entries: Vec<(&str, Value)>) -> Object {
    let mut object = Object::new();
    for (key, value) in entries {
        object.insert(key, value);
    }
    object
}

#[test]
fn button_callbacks_decode_from_all_envelope_shapes() {
    let cases = [
        json!({"action": {"value": "inc"}}),
        json!({"action": {"value": {"actionId": "inc", "cardId": "card-1"}, "tag": "button"}}),
        json!({"event": {"action": {"value": {"actionId": "inc"}}}}),
        json!({
            "schema": "2.0",
            "header": {"event_id": "evt_test", "event_type": "card.action.trigger"},
            "event": {
                "operator": {"open_id": "ou_test"},
                "token": "callback-token",
                "action": {"value": {"actionId": "inc", "cardId": "card-1"}, "tag": "button", "name": "inc"}
            }
        }),
    ];
    for payload in cases {
        let interaction = decode_no_forms(payload).expect("button callback decodes");
        assert_eq!(interaction.action_id.as_deref(), Some("inc"));
        assert_eq!(interaction.value, None);
        assert_eq!(interaction.patch, None);
    }
}

#[test]
fn event_action_is_preferred_and_extra_fields_are_tolerated() {
    let preferred = decode_no_forms(json!({
        "action": {"value": "top"},
        "event": {"action": {"value": {"actionId": "from-event"}, "extra": true}, "extra": 1},
        "unknown": [1, 2, 3]
    }))
    .expect("callback decodes");
    assert_eq!(preferred.action_id.as_deref(), Some("from-event"));

    let fallback = decode_no_forms(json!({
        "event": {"extra": "ignored"},
        "action": {"value": "from-top", "tag": "button"}
    }))
    .expect("callback decodes");
    assert_eq!(fallback.action_id.as_deref(), Some("from-top"));
}

#[test]
fn malformed_payload_and_action_shapes_return_deterministic_errors() {
    assert_error(
        json!([]),
        "payload-not-object",
        "callback payload must be a JSON object",
    );
    assert_error(
        json!("not an object"),
        "payload-not-object",
        "callback payload must be a JSON object",
    );
    assert_error(
        json!(null),
        "payload-not-object",
        "callback payload must be a JSON object",
    );
    assert_error(
        json!({}),
        "missing-action",
        "callback payload is missing an action object",
    );
    assert_error(
        json!({"event": {"token": "t"}}),
        "missing-action",
        "callback payload is missing an action object",
    );
    assert_error(
        json!({"action": 7}),
        "invalid-action",
        "callback action must be a JSON object",
    );
    assert_error(
        json!({"event": {"action": null}, "action": {"value": "inc"}}),
        "invalid-action",
        "callback action must be a JSON object",
    );
    assert_error(
        json!({"action": {}}),
        "unrecognized-action",
        "callback action does not match a supported button, select, input, or form shape",
    );
    assert_error(
        json!({"action": {"value": 7}}),
        "unrecognized-action",
        "callback action does not match a supported button, select, input, or form shape",
    );
    assert_error(
        json!({"action": {"value": {"actionId": "inc"}, "option": "web", "input_value": "x"}}),
        "unrecognized-action",
        "callback action does not match a supported button, select, input, or form shape",
    );
}

#[test]
fn action_id_errors_are_strict_and_deterministic() {
    assert_error(
        json!({"action": {"value": {"kind": "number"}}}),
        "missing-action-id",
        "callback action is missing an actionId",
    );
    assert_error(
        json!({"action": {"value": {}}}),
        "missing-action-id",
        "callback action is missing an actionId",
    );
    assert_error(
        json!({"action": {"value": {"actionId": 7}}}),
        "non-string-action-id",
        "callback actionId must be a string",
    );
    assert_error(
        json!({"action": {"value": ""}}),
        "invalid-action-id",
        "callback actionId \"\" is not a valid instance path",
    );
    assert_error(
        json!({"action": {"input_value": "5"}}),
        "missing-action-id",
        "callback action is missing an actionId",
    );
    assert_error(
        json!({"action": {"option": "web"}}),
        "missing-action-id",
        "callback action is missing an actionId",
    );
    assert_error(
        json!({"action": {"value": {"actionId": 7}, "option": "web"}}),
        "non-string-action-id",
        "callback actionId must be a string",
    );
    assert_error(
        json!({"action": {"value": {"actionId": ""}, "input_value": "5"}}),
        "invalid-action-id",
        "callback actionId \"\" is not a valid instance path",
    );
}

#[test]
fn select_callbacks_decode_option_as_value() {
    let interaction = decode_no_forms(json!({
        "action": {"value": {"actionId": "sel"}, "option": "low", "tag": "select_static"}
    }))
    .expect("select callback decodes");
    assert_eq!(interaction.action_id.as_deref(), Some("sel"));
    assert_eq!(interaction.value, Some(Value::String("low".to_owned())));
    assert_eq!(interaction.patch, None);

    let string_id = decode_no_forms(json!({
        "action": {"value": "sel", "option": "high"}
    }))
    .expect("select callback decodes");
    assert_eq!(string_id.action_id.as_deref(), Some("sel"));
    assert_eq!(string_id.value, Some(Value::String("high".to_owned())));
}

#[test]
fn input_callbacks_decode_text_and_numeric_values() {
    let text = decode_no_forms(json!({
        "action": {"value": {"actionId": "note"}, "input_value": "hello", "tag": "input"}
    }))
    .expect("input callback decodes");
    assert_eq!(text.action_id.as_deref(), Some("note"));
    assert_eq!(text.value, Some(Value::String("hello".to_owned())));

    let numeric = decode_no_forms(json!({
        "action": {
            "value": {"actionId": "root.children[0]", "kind": "number"},
            "input_value": "5"
        }
    }))
    .expect("numeric input callback decodes");
    assert_eq!(numeric.action_id.as_deref(), Some("root.children[0]"));
    assert_eq!(numeric.value, Some(number(5.0)));

    let non_string_input = decode_no_forms(json!({
        "action": {"value": {"actionId": "note", "kind": "number"}, "input_value": 7}
    }))
    .expect("numeric JSON input decodes");
    assert_eq!(non_string_input.value, Some(number(7.0)));
}

#[test]
fn numeric_input_uses_reference_number_syntax() {
    for (raw, expected) in [
        ("5", 5.0),
        (" 1,234,567.89 ", 1_234_567.89),
        ("-42", -42.0),
        (".5", 0.5),
        ("-.5", -0.5),
        ("+5", 5.0),
        ("+.5", 0.5),
        ("+1,234.5", 1_234.5),
        ("2,000,000", 2_000_000.0),
        ("0", 0.0),
    ] {
        let interaction = decode_no_forms(json!({
            "action": {
                "value": {"actionId": "points", "kind": "number"},
                "input_value": raw
            }
        }))
        .expect("numeric input decodes");
        assert_eq!(interaction.value, Some(number(expected)), "raw {raw:?}");
    }
}

#[test]
fn numeric_input_retains_raw_string_when_unparseable_or_non_finite() {
    let overflow = "9".repeat(400);
    let cases = [
        "",
        "   ",
        "abc",
        "1e3",
        "+",
        "-",
        "+-5",
        "++5",
        "1,23",
        "1.",
        ".",
        "12,34,567",
        overflow.as_str(),
    ];
    for raw in cases {
        let interaction = decode_no_forms(json!({
            "action": {
                "value": {"actionId": "points", "kind": "number"},
                "input_value": raw
            }
        }))
        .expect("numeric input decodes");
        assert_eq!(
            interaction.value,
            Some(Value::String(raw.to_owned())),
            "raw {raw:?}"
        );
    }
}

#[test]
fn leading_plus_numeric_callbacks_coerce_standalone_and_in_forms() {
    let standalone = decode_no_forms(json!({
        "action": {
            "value": {"actionId": "points", "kind": "number"},
            "input_value": "+5"
        }
    }))
    .expect("positive signed numeric input decodes");
    assert_eq!(standalone.value, Some(number(5.0)));

    let forms = channel_forms();
    let form_id = form_path(&forms);
    let form = decode(
        json!({
            "action": {
                "value": {"actionId": form_id},
                "form_value": {"title": "Task", "points": "+5"}
            }
        }),
        &forms,
    )
    .expect("positive signed form field decodes");
    assert_eq!(
        form.patch.as_ref().and_then(|patch| patch.get("points")),
        Some(&number(5.0))
    );
}

#[test]
fn form_submit_matches_channel_form_and_filters_patch() {
    let forms = channel_forms();
    let form_id = form_path(&forms);
    assert_eq!(
        forms[0].field_names().collect::<Vec<_>>(),
        ["title", "desc", "points", "team", "due"]
    );

    let interaction = decode(
        json!({
            "event": {
                "action": {
                    "value": {"actionId": form_id},
                    "name": "submit",
                    "form_value": {
                        "title": "Login bug",
                        "desc": "Steps to reproduce",
                        "points": "2,000,000",
                        "team": "web",
                        "due": "2026-09-01",
                        "unknown": "ignored",
                        "$title": "ignored dollar key",
                        "extra": 123
                    }
                }
            }
        }),
        &forms,
    )
    .expect("form submit decodes");
    assert_eq!(interaction.action_id.as_deref(), Some(form_id.as_str()));
    assert_eq!(interaction.value, None);
    assert_eq!(
        interaction.patch,
        Some(patch(vec![
            ("title", string("Login bug")),
            ("desc", string("Steps to reproduce")),
            ("points", number(2_000_000.0)),
            ("team", string("web")),
            ("due", string("2026-09-01")),
        ]))
    );
}

#[test]
fn form_submit_uses_value_action_id_or_name_fallback() {
    let forms = channel_forms();
    let form_id = form_path(&forms);

    let by_name = decode(
        json!({
            "action": {
                "name": form_id,
                "form_value": {"title": "A", "points": "5"}
            }
        }),
        &forms,
    )
    .expect("name fallback decodes");
    assert_eq!(by_name.action_id.as_deref(), Some(form_id.as_str()));
    assert_eq!(
        by_name.patch,
        Some(patch(
            vec![("title", string("A")), ("points", number(5.0)),]
        ))
    );

    let value_wins = decode(
        json!({
            "action": {
                "value": {"actionId": form_id, "cardId": "card-1"},
                "name": "not-the-form",
                "form_value": {"title": "B"}
            }
        }),
        &forms,
    )
    .expect("value actionId wins");
    assert_eq!(value_wins.action_id.as_deref(), Some(form_id.as_str()));

    let object_without_action_id = decode(
        json!({
            "action": {
                "value": {"kind": "form"},
                "name": form_id,
                "form_value": {"title": "C"}
            }
        }),
        &forms,
    )
    .expect("name fallback after object without actionId");
    assert_eq!(
        object_without_action_id.action_id.as_deref(),
        Some(form_id.as_str())
    );

    let string_value = decode(
        json!({
            "action": {
                "value": form_id,
                "form_value": {"title": "D"}
            }
        }),
        &forms,
    )
    .expect("string value actionId decodes");
    assert_eq!(string_value.action_id.as_deref(), Some(form_id.as_str()));
}

#[test]
fn form_submit_coerces_numeric_fields_and_drops_invalid_values() {
    let forms = channel_forms();
    let form_id = form_path(&forms);
    let decode_points = |points: JsonValue| {
        decode(
            json!({
                "action": {
                    "value": {"actionId": form_id},
                    "form_value": {"title": "Task", "points": points, "team": "core"}
                }
            }),
            &forms,
        )
        .expect("form submit decodes")
    };

    for (raw, expected) in [
        ("5", 5.0),
        (" 1,234.5 ", 1_234.5),
        ("-3", -3.0),
        ("-.5", -0.5),
        ("+5", 5.0),
        ("+.5", 0.5),
        ("+1,234.5", 1_234.5),
        ("2,000,000", 2_000_000.0),
    ] {
        let interaction = decode_points(json!(raw));
        assert_eq!(
            interaction.patch.as_ref().and_then(|p| p.get("points")),
            Some(&number(expected)),
            "raw {raw:?}"
        );
    }

    let overflow = "9".repeat(400);
    for raw in [
        "",
        "   ",
        "abc",
        "1e3",
        "+",
        "+-5",
        "1,23",
        "1.",
        overflow.as_str(),
    ] {
        let interaction = decode_points(json!(raw));
        let patch = interaction.patch.expect("patch present");
        assert!(!patch.contains_key("points"), "raw {raw:?} must be dropped");
        assert_eq!(patch.get("title"), Some(&string("Task")));
        assert_eq!(patch.get("team"), Some(&string("core")));
    }

    let json_number = decode_points(json!(8));
    assert_eq!(
        json_number.patch.as_ref().and_then(|p| p.get("points")),
        Some(&number(8.0))
    );
    let json_bool = decode_points(json!(true));
    assert_eq!(
        json_bool.patch.as_ref().and_then(|p| p.get("points")),
        Some(&Value::Bool(true))
    );

    let empty_submit = decode(
        json!({
            "action": {
                "value": {"actionId": form_id},
                "form_value": {}
            }
        }),
        &forms,
    )
    .expect("empty form submit decodes");
    assert_eq!(empty_submit.patch, Some(Object::new()));
}

#[test]
fn form_submit_without_matching_form_passes_field_names_without_coercion() {
    let interaction = decode_no_forms(json!({
        "action": {
            "name": "frm",
            "form_value": {
                "title": "bubu",
                "points": "3",
                "team": "web",
                "unknown": {"nested": [1, 2]}
            }
        }
    }))
    .expect("unmatched form decodes");
    assert_eq!(interaction.action_id.as_deref(), Some("frm"));
    assert_eq!(
        interaction.patch,
        Some(patch(vec![
            ("title", string("bubu")),
            ("points", string("3")),
            ("team", string("web")),
            (
                "unknown",
                Value::Object(patch(vec![(
                    "nested",
                    Value::Array(vec![number(1.0), number(2.0)]),
                ),])),
            ),
        ]))
    );

    let forms = channel_forms();
    let mismatched = decode(
        json!({
            "action": {
                "value": {"actionId": "other"},
                "form_value": {"points": "5", "title": "kept"}
            }
        }),
        &forms,
    )
    .expect("unmatched form id decodes");
    assert_eq!(mismatched.action_id.as_deref(), Some("other"));
    assert_eq!(
        mismatched.patch,
        Some(patch(vec![
            ("points", string("5")),
            ("title", string("kept")),
        ]))
    );
}

#[test]
fn reference_callback_fixtures_decode_all_shapes() {
    let button = decode_fixture("callback-button.json", &[]).expect("button fixture decodes");
    assert_eq!(button.action_id.as_deref(), Some("inc"));
    assert_eq!(button.value, None);
    assert_eq!(button.patch, None);

    let select = decode_fixture("callback-select.json", &[]).expect("select fixture decodes");
    assert_eq!(select.action_id.as_deref(), Some("sel"));
    assert_eq!(select.value, Some(string("low")));
    assert_eq!(select.patch, None);

    let input = decode_fixture("callback-input.json", &[]).expect("input fixture decodes");
    assert_eq!(input.action_id.as_deref(), Some("note"));
    assert_eq!(input.value, Some(string("hello")));
    assert_eq!(input.patch, None);

    let numeric =
        decode_fixture("callback-input-number.json", &[]).expect("numeric input fixture decodes");
    assert_eq!(numeric.action_id.as_deref(), Some("root.children[0]"));
    assert_eq!(numeric.value, Some(number(2_000_000.0)));

    let unmatched =
        decode_fixture("callback-form-submit.json", &[]).expect("unmatched form fixture decodes");
    assert_eq!(unmatched.action_id.as_deref(), Some("frm"));
    assert_eq!(unmatched.value, None);
    assert_eq!(
        unmatched.patch,
        Some(patch(vec![
            ("title", string("bubu")),
            ("points", string("3")),
            ("team", string("web")),
        ]))
    );
}

#[test]
fn checked_in_form_fixture_matches_channel_form() {
    let forms = channel_forms();
    let form_id = form_path(&forms);
    let interaction = decode_fixture("callback-form-submit-channel.json", &forms)
        .expect("matching form fixture decodes");
    assert_eq!(interaction.action_id.as_deref(), Some(form_id.as_str()));
    assert_eq!(interaction.value, None);
    assert_eq!(
        interaction.patch,
        Some(patch(vec![
            ("title", string("bubu")),
            ("points", number(1_234.5)),
            ("team", string("web")),
        ]))
    );
}

#[test]
fn decoded_channel_form_fixture_applies_through_session() {
    let channel = FeishuChannel::new(FeishuConfig::default()).expect("channel constructs");
    let (mut session, opened) = channel.open_ready(&MessageRecord::new(FORM_SOURCE));
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);

    let interaction = decode_fixture("callback-form-submit-channel.json", &opened.forms)
        .expect("matching form fixture decodes");
    let applied = session.apply_interaction(interaction);
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$title"),
        Some(&string("bubu"))
    );
    assert_eq!(
        session.snapshot().state().get("$points"),
        Some(&number(1_234.5))
    );
    assert_eq!(
        session.snapshot().state().get("$team"),
        Some(&string("web"))
    );
    assert!(session.snapshot().state().get("$unknown").is_none());
}

#[test]
fn absent_form_value_never_fabricates_a_patch() {
    let forms = channel_forms();
    let form_id = form_path(&forms);
    let interaction = decode(
        json!({
            "action": {
                "value": {"actionId": form_id},
                "name": form_id
            }
        }),
        &forms,
    )
    .expect("button callback decodes");
    assert_eq!(interaction.action_id.as_deref(), Some(form_id.as_str()));
    assert_eq!(interaction.value, None);
    assert_eq!(interaction.patch, None);
}

#[test]
fn form_submit_errors_are_strict_and_deterministic() {
    let forms = channel_forms();
    let form_id = form_path(&forms);

    for payload in [
        json!({"action": {"form_value": "not-an-object", "name": form_id}}),
        json!({"action": {"form_value": [], "name": form_id}}),
        json!({"action": {"form_value": null, "name": form_id}}),
        json!({"action": {"form_value": 7, "name": form_id}}),
    ] {
        let error = decode(payload, &forms).expect_err("non-object form_value must fail");
        assert_eq!(error.code(), "invalid-form-value");
        assert_eq!(error.message(), "form_value must be a JSON object");
    }

    for payload in [
        json!({"action": {"form_value": {}}}),
        json!({"action": {"form_value": {"title": "x"}}}),
    ] {
        let error = decode(payload, &forms).expect_err("missing form id must fail");
        assert_eq!(error.code(), "missing-form-id");
        assert_eq!(error.message(), "form submit callback is missing a form id");
    }

    let non_string_name = decode(json!({"action": {"form_value": {}, "name": 7}}), &forms)
        .expect_err("non-string form name must fail");
    assert_eq!(non_string_name.code(), "invalid-form-id");
    assert_eq!(
        non_string_name.message(),
        "form submit callback form id must be a string"
    );

    for payload in [
        json!({"action": {"form_value": {}, "name": ""}}),
        json!({"action": {"form_value": {}, "value": {"actionId": ""}}}),
        json!({"action": {"form_value": {}, "value": ""}}),
    ] {
        let error = decode(payload, &forms).expect_err("unparseable form id must fail");
        assert_eq!(error.code(), "invalid-form-id");
        assert_eq!(
            error.message(),
            "form submit callback id \"\" is not a valid instance path"
        );
    }

    let non_string_action_id = decode(
        json!({
            "action": {
                "form_value": {},
                "value": {"actionId": 7},
                "name": form_id
            }
        }),
        &forms,
    )
    .expect_err("non-string form actionId must fail");
    assert_eq!(non_string_action_id.code(), "non-string-action-id");
    assert_eq!(
        non_string_action_id.message(),
        "callback actionId must be a string"
    );

    let invalid_value_shape = decode(
        json!({
            "action": {"form_value": {}, "value": 5, "name": form_id}
        }),
        &forms,
    )
    .expect_err("non-string/object action value must fail");
    assert_eq!(invalid_value_shape.code(), "unrecognized-action");
    assert_eq!(
        invalid_value_shape.message(),
        "callback action does not match a supported button, select, input, or form shape"
    );
}

#[test]
fn form_submit_reports_unrepresentable_checked_values() {
    let forms = channel_forms();
    let form_id = form_path(&forms);
    let payload = json!({
        "action": {
            "value": {"actionId": form_id},
            "form_value": {"title": u64::MAX, "points": "5"}
        }
    });
    let error = decode(payload, &forms).expect_err("unrepresentable value must fail");
    assert_eq!(error.code(), "invalid-value");
    assert_eq!(
        error.message(),
        "callback field \"title\" value cannot be represented: number cannot be represented exactly as a finite f64"
    );

    let unmatched = decode_no_forms(json!({
        "action": {"name": "frm", "form_value": {"title": u64::MAX}}
    }))
    .expect_err("unrepresentable unmatched value must fail");
    assert_eq!(unmatched.code(), "invalid-value");
    assert_eq!(
        unmatched.message(),
        "callback field \"title\" value cannot be represented: number cannot be represented exactly as a finite f64"
    );
}
