//! Minimized regressions for the out-of-band Feishu fuzz targets.
//!
//! These are ordinary deterministic tests under the normal workspace gate;
//! the cargo-fuzz targets under `fuzz/` remain manual/scheduled smoke tooling
//! per ADR 0009.

use crabui_channel_feishu::{
    FeishuCard, FeishuChannel, FeishuConfig, FormSpec, MessageRecord, decode_card_action,
    validate_feishu,
};
use serde_json::{Value as JsonValue, json};

fn channel() -> FeishuChannel {
    FeishuChannel::new(FeishuConfig::default()).expect("channel constructs")
}

fn representative_forms() -> Vec<FormSpec> {
    let source = r#"$title = ""
$points = 3
$team = "core"
$due = ""
root = Root([frm])
frm = Form("New task", "Create", [TextInput("Title", $title), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")]), DatePicker("Due", $due)])
"#;
    let result = channel().open_ready(&MessageRecord::new(source)).1;
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    result.forms
}

#[test]
fn fuzz_regression_callback_tricky_bytes_are_total_and_deterministic() {
    let forms = representative_forms();
    let overflow = "9".repeat(400);
    let nested = format!("{}{}", "[".repeat(100), "]".repeat(100));
    let form_overflow = format!(
        r#"{{"action":{{"name":"root.children[0]","form_value":{{"points":"{overflow}","title":"ok","extra":{{"nested":[1,2,3]}}}}}}}}"#
    );
    let cases: Vec<Vec<u8>> = vec![
        b"not json at all".to_vec(),
        b"[]".to_vec(),
        b"null".to_vec(),
        b"{}".to_vec(),
        nested.clone().into_bytes(),
        br#"{"action":{"value":{"actionId":"root.children[0]","kind":"number"},"input_value":"-0.5"}}"#.to_vec(),
        br#"{"action":{"value":{"actionId":"root.children[0]"},"input_value":"1,234,567.25","tag":"input"}}"#.to_vec(),
        br#"{"action":{"value":{"actionId":"root.children[0]","kind":"number"},"input_value":"1e3"}}"#.to_vec(),
        br#"{"action":{"value":{"actionId":""}},"event":{"action":{"value":"inc"}}}"#.to_vec(),
        br#"{"action":{"value":"inc"},"action":{"value":"inc"}}"#.to_vec(),
        form_overflow.into_bytes(),
        r#"{"action":{"name":"root.children[0]","form_value":{"title":"line\u0000break\\nemoji😀","points":"5"}}}"#
            .to_owned()
            .into_bytes(),
        format!(
            r#"{{"action":{{"name":"root.children[0]","form_value":{nested}}}}}"#
        )
        .into_bytes(),
    ];

    for bytes in cases {
        let parsed = serde_json::from_slice::<JsonValue>(&bytes);
        let Ok(payload) = parsed else {
            continue;
        };
        let first = decode_card_action(&payload, &forms);
        let second = decode_card_action(&payload, &forms);
        assert_eq!(first, second, "input bytes: {bytes:?}");
        let unmatched_first = decode_card_action(&payload, &[]);
        let unmatched_second = decode_card_action(&payload, &[]);
        assert_eq!(unmatched_first, unmatched_second, "input bytes: {bytes:?}");
    }
}

#[test]
fn fuzz_regression_deep_and_invalid_card_json_is_rejected_without_panicking() {
    let mut value = json!({"tag": "markdown", "content": "leaf"});
    for _ in 0..120 {
        value = json!({
            "tag": "column_set",
            "columns": [{"tag": "column", "elements": [value]}]
        });
    }
    let deep_card = json!({
        "schema": "2.0",
        "config": {"update_multi": true},
        "body": {"elements": [value]}
    });
    let first_card = FeishuCard::from_json(deep_card.clone());
    let second_card = FeishuCard::from_json(deep_card);
    let first = validate_feishu(&first_card).expect_err("deep card must be rejected");
    let second = validate_feishu(&second_card).expect_err("deep card must be rejected");
    assert_eq!(first, second);
    assert!(first.iter().any(|issue| issue.rule() == "depth"));
    assert!(!first_card.fallback_text().is_empty());
    assert!(first_card.fallback_text().chars().count() <= 200);

    let nested_array: JsonValue =
        serde_json::from_str(&format!("{}{}", "[".repeat(100), "]".repeat(100)))
            .expect("nested JSON array parses");
    let invalid_values = vec![
        json!({"schema": "2.0", "body": {"elements": [nested_array]}}),
        json!({"schema": "2.0", "body": {"elements": [{"tag": "markdown"}]}}),
        json!({
            "schema": "2.0",
            "config": {"update_multi": true},
            "body": {"elements": [{"tag": "div", "text": {"tag": "plain_text", "content": 7}}]}
        }),
        json!({
            "schema": "2.0",
            "config": {"update_multi": true},
            "header": {"title": {"tag": "plain_text", "content": "T"}, "template": 5},
            "body": {"elements": [{"tag": "form", "name": "bad", "elements": []}]}
        }),
    ];
    for value in invalid_values {
        let first = validate_feishu(&FeishuCard::from_json(value.clone()));
        let second = validate_feishu(&FeishuCard::from_json(value));
        assert_eq!(first, second);
        assert!(first.is_err(), "invalid card must be rejected");
    }
}

#[test]
fn fuzz_regression_collision_programs_return_neutral_fallback() {
    let programs = [
        r#"$root = ""
f1 = Form("A", "Go", [TextInput("X", $root)])
f2 = Form("B", "Go", [NumberInput("Y", $root)])
root = Root([f1, f2])
"#,
        r#"$x = ""
a = TextInput("A", $x)
b = TextInput("B", $x)
c = Select("C", $x, [Option("one", "One")])
root = Root([a, b, c])
"#,
        r#"$veryLongVariableNameForPoints = 3
formWithAVeryLongStatementName = Form("Long", "Save", [NumberInput("Points", $veryLongVariableNameForPoints), NumberInput("Again", $veryLongVariableNameForPoints)])
root = Root([formWithAVeryLongStatementName])
"#,
    ];

    for source in programs {
        let result = channel().open_ready(&MessageRecord::new(source)).1;
        assert_eq!(result.card.fallback_text(), "…", "source:\n{source}");
        assert_eq!(
            result.card.as_json()["body"]["elements"],
            json!([{"tag": "markdown", "content": "…"}]),
            "source:\n{source}"
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code() == "render-error"),
            "missing render-error for source:\n{source}\ndiagnostics: {:?}",
            result.diagnostics
        );
        assert!(validate_feishu(&result.card).is_ok());
    }
}
