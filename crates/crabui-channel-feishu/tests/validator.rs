//! Public-API tests for the Feishu structural card validator.

use crabui_channel_feishu::{FeishuCard, ValidationErrors, validate_feishu};
use serde_json::{Value, json};

fn card(value: Value) -> FeishuCard {
    FeishuCard::from_json(value)
}

fn errors_for(value: Value) -> ValidationErrors {
    validate_feishu(&card(value)).expect_err("card must fail validation")
}

fn assert_single_issue(value: Value, path: &str, rule: &str, message: &str) {
    let errors = errors_for(value);
    assert_eq!(
        errors.len(),
        1,
        "expected exactly one issue, got: {errors:?}"
    );
    let issue = &errors.issues()[0];
    assert_eq!(issue.path(), path);
    assert_eq!(issue.rule(), rule);
    assert_eq!(issue.message(), message);
}

fn base_card() -> Value {
    json!({
        "schema": "2.0",
        "config": {"update_multi": true},
        "header": {
            "title": {"tag": "plain_text", "content": "Title"},
            "template": "blue"
        },
        "body": {
            "elements": [{"tag": "markdown", "content": "Hello"}]
        }
    })
}

#[test]
fn crate_root_exposes_structural_validation_types_without_collision() {
    let _: Option<crabui_channel_feishu::ValidationIssue> = None;
    let _: Option<crabui_channel_feishu::ValidationErrors> = None;
    let _: Option<crabui_channel_feishu::FormValidationIssue> = None;
    let validator: fn(&FeishuCard) -> Result<(), ValidationErrors> = validate_feishu;
    assert!(validator(&card(base_card())).is_ok());
}

#[test]
fn valid_minimal_card_passes() {
    let result = validate_feishu(&card(base_card()));
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn config_and_header_are_optional() {
    let value = json!({
        "schema": "2.0",
        "body": {"elements": [{"tag": "markdown", "content": "Hello"}]}
    });
    assert!(validate_feishu(&card(value)).is_ok());
}

#[test]
fn non_object_card_is_rejected() {
    assert_single_issue(
        json!(["not", "a", "card"]),
        "$",
        "envelope",
        "card must be a JSON object",
    );
}

#[test]
fn schema_must_be_exactly_2_0() {
    for schema in [json!("1.0"), json!(2.0), Value::Null] {
        let mut value = base_card();
        value["schema"] = schema;
        assert_single_issue(value, "$.schema", "schema", "schema must be \"2.0\"");
    }

    let mut missing = base_card();
    missing
        .as_object_mut()
        .expect("object")
        .remove("schema")
        .expect("schema key");
    assert_single_issue(missing, "$.schema", "schema", "schema must be \"2.0\"");
}

#[test]
fn config_must_be_an_object_and_update_multi_must_be_true_when_present() {
    let mut value = base_card();
    value["config"] = json!("bad");
    assert_single_issue(value, "$.config", "config", "config must be a JSON object");

    let mut value = base_card();
    value["config"] = json!({"update_multi": false});
    assert_single_issue(
        value,
        "$.config.update_multi",
        "config.update_multi",
        "config.update_multi must be true",
    );

    let mut value = base_card();
    value["config"] = json!({});
    assert!(validate_feishu(&card(value)).is_ok());
}

#[test]
fn streaming_mode_true_is_rejected() {
    let mut value = base_card();
    value["config"]["streaming_mode"] = json!(true);
    assert_single_issue(
        value,
        "$.config.streaming_mode",
        "config.streaming_mode",
        "config.streaming_mode must not be true",
    );

    let mut value = base_card();
    value["config"]["streaming_mode"] = json!(false);
    assert!(validate_feishu(&card(value)).is_ok());

    let mut value = base_card();
    value["config"]["streaming_mode"] = json!("yes");
    assert_single_issue(
        value,
        "$.config.streaming_mode",
        "config.streaming_mode",
        "config.streaming_mode must be a boolean",
    );
}

#[test]
fn header_shape_title_text_object_and_template_are_validated() {
    let mut value = base_card();
    value["header"] = json!([]);
    assert_single_issue(value, "$.header", "header", "header must be a JSON object");

    let mut value = base_card();
    value["header"]["title"] = json!({"tag": "lark_md", "content": "Title"});
    assert_single_issue(
        value,
        "$.header.title",
        "header.title",
        "header.title must be a plain_text text object",
    );

    let mut value = base_card();
    value["header"]["title"] = json!({"tag": "plain_text", "content": 7});
    assert_single_issue(
        value,
        "$.header.title",
        "header.title",
        "header.title must be a plain_text text object",
    );

    let mut value = base_card();
    value["header"] = json!({"template": "blue"});
    assert_single_issue(
        value,
        "$.header.title",
        "header.title",
        "header.title must be a plain_text text object",
    );

    let mut value = base_card();
    value["header"]["template"] = json!(3);
    assert_single_issue(
        value,
        "$.header.template",
        "header.template",
        "header.template must be a string",
    );
}

#[test]
fn body_shape_and_elements_array_are_validated() {
    let mut value = base_card();
    value["body"] = json!("bad");
    assert_single_issue(value, "$.body", "body", "body must be a JSON object");

    let mut value = base_card();
    value["body"] = json!({});
    assert_single_issue(
        value,
        "$.body.elements",
        "body.elements",
        "body.elements must be an array",
    );

    let mut value = base_card();
    value["body"]["elements"] = json!({});
    assert_single_issue(
        value,
        "$.body.elements",
        "body.elements",
        "body.elements must be an array",
    );
}

#[test]
fn validation_errors_display_error_and_order_are_deterministic() {
    let value = json!({
        "schema": "1.0",
        "config": {"update_multi": false, "streaming_mode": true},
        "header": {"title": {"tag": "plain_text", "content": "Title"}, "template": 4},
        "body": {"elements": []}
    });
    let first = errors_for(value.clone());
    let second = errors_for(value);

    assert_eq!(first, second);
    assert_eq!(first.len(), 4);
    assert!(!first.is_empty());
    assert_eq!(first.iter().count(), first.len());

    let paths: Vec<&str> = first.issues().iter().map(|issue| issue.path()).collect();
    assert_eq!(
        paths,
        [
            "$.schema",
            "$.config.update_multi",
            "$.config.streaming_mode",
            "$.header.template"
        ]
    );
    let rules: Vec<&str> = first.issues().iter().map(|issue| issue.rule()).collect();
    assert_eq!(
        rules,
        [
            "schema",
            "config.update_multi",
            "config.streaming_mode",
            "header.template"
        ]
    );

    let display = first.to_string();
    assert!(display.starts_with("Feishu card validation failed with 4 issue(s)"));
    assert!(display.contains("$.schema: [schema] schema must be \"2.0\""));
    assert!(
        display.contains("$.header.template: [header.template] header.template must be a string")
    );
    let _: &dyn std::error::Error = &first;
}
