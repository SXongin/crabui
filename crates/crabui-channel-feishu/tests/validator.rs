//! Public-API tests for the Feishu structural card validator.

#[allow(dead_code)]
mod common;

use common::read_golden;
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

fn body_card(element: Value) -> Value {
    json!({
        "schema": "2.0",
        "config": {"update_multi": true},
        "body": {"elements": [element]}
    })
}

fn body_card_many(elements: Vec<Value>) -> Value {
    json!({
        "schema": "2.0",
        "config": {"update_multi": true},
        "body": {"elements": elements}
    })
}

fn plain_text(content: &str) -> Value {
    json!({"tag": "plain_text", "content": content})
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

#[test]
fn body_elements_must_be_objects_with_whitelisted_tags() {
    assert_single_issue(
        body_card(json!("not an element")),
        "$.body.elements[0]",
        "element",
        "element must be a JSON object",
    );

    assert_single_issue(
        body_card(json!({"content": "x"})),
        "$.body.elements[0].tag",
        "tag",
        "element tag must be a string",
    );

    assert_single_issue(
        body_card(json!({"tag": 3})),
        "$.body.elements[0].tag",
        "tag",
        "element tag must be a string",
    );

    assert_single_issue(
        body_card(json!({"tag": "iframe"})),
        "$.body.elements[0].tag",
        "tag",
        "unknown element tag \"iframe\"",
    );
}

#[test]
fn plain_text_is_only_allowed_inside_text_objects() {
    assert_single_issue(
        body_card(json!({"tag": "plain_text", "content": "x"})),
        "$.body.elements[0]",
        "plain_text",
        "plain_text is only allowed in text objects",
    );

    assert_single_issue(
        body_card(json!({
            "tag": "markdown",
            "content": "x",
            "extra": {"tag": "plain_text", "content": "hidden"}
        })),
        "$.body.elements[0].extra",
        "plain_text",
        "plain_text is only allowed in text objects",
    );

    assert_single_issue(
        body_card(json!({
            "tag": "div",
            "text": {"tag": "lark_md", "content": "x"}
        })),
        "$.body.elements[0].text",
        "plain_text",
        "div.text must be a plain_text text object",
    );

    let valid = body_card(json!({"tag": "div", "text": plain_text("muted")}));
    assert!(validate_feishu(&card(valid)).is_ok());
}

#[test]
fn markdown_content_must_be_a_string() {
    assert_single_issue(
        body_card(json!({"tag": "markdown", "content": 4})),
        "$.body.elements[0].content",
        "markdown",
        "markdown.content must be a string",
    );
    let valid = body_card(json!({"tag": "hr"}));
    assert!(validate_feishu(&card(valid)).is_ok());
}

#[test]
fn column_sets_and_columns_validate_shape_and_recurse() {
    assert_single_issue(
        body_card(json!({"tag": "column_set"})),
        "$.body.elements[0].columns",
        "column_set",
        "column_set.columns must be a non-empty array",
    );

    assert_single_issue(
        body_card(json!({"tag": "column_set", "columns": []})),
        "$.body.elements[0].columns",
        "column_set",
        "column_set.columns must be a non-empty array",
    );

    assert_single_issue(
        body_card(json!({"tag": "column_set", "columns": [{"tag": "markdown", "content": "x"}]})),
        "$.body.elements[0].columns[0].tag",
        "column_set",
        "column_set column must have tag \"column\"",
    );

    assert_single_issue(
        body_card(json!({
            "tag": "column_set",
            "columns": [{"tag": "column", "elements": "bad"}]
        })),
        "$.body.elements[0].columns[0].elements",
        "column",
        "column.elements must be an array",
    );

    assert_single_issue(
        body_card(json!({
            "tag": "column_set",
            "columns": [{
                "tag": "column",
                "elements": [{"tag": "markdown"}]
            }]
        })),
        "$.body.elements[0].columns[0].elements[0].content",
        "markdown",
        "markdown.content must be a string",
    );

    let valid = body_card(json!({
        "tag": "column_set",
        "flex_mode": "flow",
        "columns": [{"tag": "column", "width": "auto", "elements": [{"tag": "hr"}]}]
    }));
    assert!(validate_feishu(&card(valid)).is_ok());
}

#[test]
fn control_shapes_and_text_objects_are_validated() {
    assert_single_issue(
        body_card(json!({"tag": "input"})),
        "$.body.elements[0].name",
        "name",
        "name must be a non-empty string",
    );

    assert_single_issue(
        body_card(json!({"tag": "input", "name": ""})),
        "$.body.elements[0].name",
        "name",
        "name must be a non-empty string",
    );

    assert_single_issue(
        body_card(json!({
            "tag": "input",
            "name": "name",
            "label": {"tag": "lark_md", "content": "Name"}
        })),
        "$.body.elements[0].label",
        "plain_text",
        "input.label must be a plain_text text object",
    );

    assert_single_issue(
        body_card(json!({
            "tag": "select_static",
            "name": "choice",
            "options": [{"text": {"tag": "lark_md", "content": "A"}, "value": "a"}]
        })),
        "$.body.elements[0].options[0].text",
        "plain_text",
        "option text must be a plain_text text object",
    );

    assert_single_issue(
        body_card(json!({
            "tag": "select_static",
            "name": "choice",
            "options": "bad"
        })),
        "$.body.elements[0].options",
        "select_static",
        "select_static.options must be an array",
    );

    assert_single_issue(
        body_card(json!({
            "tag": "date_picker",
            "name": "due",
            "placeholder": {"tag": "lark_md", "content": "Due"}
        })),
        "$.body.elements[0].placeholder",
        "plain_text",
        "date_picker.placeholder must be a plain_text text object",
    );

    assert_single_issue(
        body_card(json!({"tag": "button"})),
        "$.body.elements[0].text",
        "plain_text",
        "button.text must be a plain_text text object",
    );

    let valid = body_card_many(vec![
        json!({
            "tag": "input",
            "name": "name",
            "label": plain_text("Name"),
            "placeholder": plain_text("Name"),
            "default_value": "Ada",
            "input_type": "multiline_text"
        }),
        json!({
            "tag": "select_static",
            "name": "choice",
            "placeholder": plain_text("choice"),
            "options": [{"text": plain_text("A"), "value": "a"}]
        }),
        json!({
            "tag": "date_picker",
            "name": "due",
            "placeholder": plain_text("Due")
        }),
        json!({
            "tag": "button",
            "text": plain_text("Go")
        }),
        json!({
            "tag": "button",
            "name": "callback",
            "text": plain_text("Go"),
            "behaviors": [{"type": "callback", "value": {"actionId": "run"}}]
        }),
    ]);
    assert!(validate_feishu(&card(valid)).is_ok());
}

#[test]
fn names_are_globally_unique_and_non_empty() {
    let duplicate = body_card_many(vec![
        json!({"tag": "input", "name": "field"}),
        json!({"tag": "input", "name": "field"}),
    ]);
    let errors = errors_for(duplicate);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors.issues()[0].path(), "$.body.elements[1].name");
    assert_eq!(errors.issues()[0].rule(), "name.duplicate");
    assert_eq!(errors.issues()[0].message(), "duplicate name \"field\"");

    assert_single_issue(
        body_card(json!({"tag": "button", "name": "", "text": plain_text("Go")})),
        "$.body.elements[0].name",
        "name",
        "name must be a non-empty string",
    );
}

#[test]
fn element_ids_are_non_empty_unique_and_at_most_twenty_characters() {
    assert_single_issue(
        body_card(json!({"tag": "chart", "element_id": "", "chart_spec": {"type": "bar"}})),
        "$.body.elements[0].element_id",
        "element_id",
        "element_id must be a non-empty string",
    );

    assert_single_issue(
        body_card(json!({"tag": "chart", "element_id": 5, "chart_spec": {"type": "bar"}})),
        "$.body.elements[0].element_id",
        "element_id",
        "element_id must be a non-empty string",
    );

    assert_single_issue(
        body_card(json!({
            "tag": "chart",
            "element_id": "abcdefghijklmnopqrstu",
            "chart_spec": {"type": "bar"}
        })),
        "$.body.elements[0].element_id",
        "element_id.length",
        "element_id \"abcdefghijklmnopqrstu\" must be at most 20 characters",
    );

    let duplicate = body_card_many(vec![
        json!({"tag": "markdown", "content": "a", "element_id": "same"}),
        json!({"tag": "markdown", "content": "b", "element_id": "same"}),
    ]);
    let errors = errors_for(duplicate);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors.issues()[0].path(), "$.body.elements[1].element_id");
    assert_eq!(errors.issues()[0].rule(), "element_id.duplicate");
    assert_eq!(
        errors.issues()[0].message(),
        "duplicate element_id \"same\""
    );

    let valid = body_card(json!({
        "tag": "markdown",
        "content": "a",
        "element_id": "abcdefghijklmnopqrst"
    }));
    assert!(validate_feishu(&card(valid)).is_ok());
}

#[test]
fn body_element_cap_is_two_hundred() {
    let elements = (0..201)
        .map(|index| json!({"tag": "markdown", "content": format!("line {index}")}))
        .collect::<Vec<_>>();
    assert_single_issue(
        body_card_many(elements),
        "$.body.elements",
        "body.elements.max",
        "body must contain at most 200 elements (found 201)",
    );
}

fn valid_form() -> Value {
    json!({
        "tag": "form",
        "name": "f_root.children[0]",
        "elements": [
            {"tag": "input", "name": "title"},
            {"tag": "select_static", "name": "team", "options": [{"text": plain_text("Core"), "value": "core"}]},
            {"tag": "date_picker", "name": "due"},
            {
                "tag": "button",
                "name": "root.children[0]",
                "text": plain_text("Submit"),
                "form_action_type": "submit",
                "value": {"actionId": "root.children[0]"}
            }
        ]
    })
}

fn valid_table() -> Value {
    json!({
        "tag": "table",
        "page_size": 1,
        "columns": [{"name": "c0", "display_name": "Task", "data_type": "text"}],
        "rows": [{"c0": "Login fix"}]
    })
}

fn valid_chart() -> Value {
    json!({
        "tag": "chart",
        "element_id": "chart_id",
        "chart_spec": {"type": "bar", "data": []}
    })
}

#[test]
fn valid_form_passes() {
    let value = body_card(valid_form());
    assert!(validate_feishu(&card(value)).is_ok());
}

#[test]
fn form_must_be_top_level() {
    let nested = json!({
        "tag": "column_set",
        "columns": [{"tag": "column", "elements": [valid_form()]}]
    });
    assert_single_issue(
        body_card(nested),
        "$.body.elements[0].columns[0].elements[0]",
        "form.top_level",
        "form must be at the top level of the card",
    );
}

#[test]
fn form_container_name_must_be_f_prefixed_form_id() {
    let mut form = valid_form();
    form["name"] = json!("bad_form");
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].name",
        "form.name",
        "form name must be \"f_<form_id>\"",
    );

    let mut form = valid_form();
    form["name"] = json!("f_");
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].name",
        "form.name",
        "form name must be \"f_<form_id>\"",
    );

    let mut form = valid_form();
    form.as_object_mut().expect("object").remove("name");
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].name",
        "name",
        "name must be a non-empty string",
    );
}

#[test]
fn form_elements_must_be_an_array() {
    let mut form = valid_form();
    form["elements"] = json!("bad");
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].elements",
        "form.elements",
        "form.elements must be an array",
    );
}

#[test]
fn form_requires_exactly_one_submit_button() {
    let mut form = valid_form();
    let elements = form["elements"].as_array_mut().expect("elements");
    elements.pop();
    assert_single_issue(
        body_card(form),
        "$.body.elements[0]",
        "form.submit",
        "form must have exactly one submit button (found 0)",
    );

    let mut form = valid_form();
    let elements = form["elements"].as_array_mut().expect("elements");
    elements.push(json!({
        "tag": "button",
        "name": "second",
        "text": plain_text("Other"),
        "form_action_type": "submit",
        "value": {"actionId": "second"}
    }));
    assert_single_issue(
        body_card(form),
        "$.body.elements[0]",
        "form.submit",
        "form must have exactly one submit button (found 2)",
    );
}

#[test]
fn form_submit_name_action_id_and_action_type_must_match_form_id() {
    let mut form = valid_form();
    form["elements"][3]["name"] = json!("wrong");
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].elements[3].name",
        "form.submit.name",
        "form submit button name must be \"root.children[0]\"",
    );

    let mut form = valid_form();
    form["elements"][3]["value"] = json!({"actionId": "wrong"});
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].elements[3].value.actionId",
        "form.submit.action",
        "form submit button action id must be \"root.children[0]\"",
    );

    let mut form = valid_form();
    form["elements"][3]
        .as_object_mut()
        .expect("object")
        .remove("value");
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].elements[3].value.actionId",
        "form.submit.action",
        "form submit button action id must be \"root.children[0]\"",
    );

    let mut form = valid_form();
    form["elements"][3]["form_action_type"] = json!("reset");
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].elements[3].form_action_type",
        "form.submit.action_type",
        "form submit button form_action_type must be \"submit\"",
    );

    let mut form = valid_form();
    form["elements"][3]
        .as_object_mut()
        .expect("object")
        .remove("form_action_type");
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].elements[3].form_action_type",
        "form.submit.action_type",
        "form submit button form_action_type must be \"submit\"",
    );
}

#[test]
fn form_field_children_are_limited_to_field_controls_and_submit() {
    let mut form = valid_form();
    form["elements"]
        .as_array_mut()
        .expect("elements")
        .insert(0, json!({"tag": "markdown", "content": "not a field"}));
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].elements[0]",
        "form.field_tag",
        "form field children must be input, select_static, date_picker, or the submit button (found \"markdown\")",
    );
}

#[test]
fn forms_cannot_contain_forms_tables_or_charts() {
    let mut form = valid_form();
    form["elements"]
        .as_array_mut()
        .expect("elements")
        .insert(0, valid_table());
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].elements[0]",
        "form.nested",
        "form cannot contain table",
    );

    let mut form = valid_form();
    form["elements"]
        .as_array_mut()
        .expect("elements")
        .insert(0, valid_chart());
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].elements[0]",
        "form.nested",
        "form cannot contain chart",
    );

    let inner = json!({
        "tag": "form",
        "name": "f_inner",
        "elements": [
            {"tag": "input", "name": "inner_field"},
            {
                "tag": "button",
                "name": "inner",
                "text": plain_text("Submit"),
                "form_action_type": "submit",
                "value": {"actionId": "inner"}
            }
        ]
    });
    let mut form = valid_form();
    form["elements"]
        .as_array_mut()
        .expect("elements")
        .insert(0, inner);
    assert_single_issue(
        body_card(form),
        "$.body.elements[0].elements[0]",
        "form.nested",
        "form cannot be nested",
    );
}

#[test]
fn table_columns_must_be_a_non_empty_array_of_unique_named_columns() {
    let table = json!({
        "tag": "table",
        "page_size": 1,
        "rows": []
    });
    assert_single_issue(
        body_card(table),
        "$.body.elements[0].columns",
        "table.columns",
        "table.columns must be a non-empty array",
    );

    let table = json!({
        "tag": "table",
        "page_size": 1,
        "columns": [],
        "rows": []
    });
    assert_single_issue(
        body_card(table),
        "$.body.elements[0].columns",
        "table.columns",
        "table.columns must be a non-empty array",
    );

    let table = json!({
        "tag": "table",
        "page_size": 1,
        "columns": [7],
        "rows": []
    });
    assert_single_issue(
        body_card(table),
        "$.body.elements[0].columns[0]",
        "table.columns",
        "table column must be a JSON object",
    );

    let table = json!({
        "tag": "table",
        "page_size": 1,
        "columns": [{"display_name": "Task"}],
        "rows": []
    });
    assert_single_issue(
        body_card(table),
        "$.body.elements[0].columns[0].name",
        "table.columns",
        "table column name must be a non-empty string",
    );

    let table = json!({
        "tag": "table",
        "page_size": 1,
        "columns": [{"name": "c0"}, {"name": "c0"}],
        "rows": []
    });
    assert_single_issue(
        body_card(table),
        "$.body.elements[0].columns[1].name",
        "table.columns",
        "duplicate table column name \"c0\"",
    );
}

#[test]
fn table_page_size_must_be_an_integer_in_range() {
    for page_size in [json!(0), json!(11), json!(1.5), json!("3"), Value::Null] {
        let table = json!({
            "tag": "table",
            "page_size": page_size,
            "columns": [{"name": "c0"}],
            "rows": []
        });
        assert_single_issue(
            body_card(table),
            "$.body.elements[0].page_size",
            "table.page_size",
            "table.page_size must be an integer in 1..=10",
        );
    }

    let missing = json!({
        "tag": "table",
        "columns": [{"name": "c0"}],
        "rows": []
    });
    assert_single_issue(
        body_card(missing),
        "$.body.elements[0].page_size",
        "table.page_size",
        "table.page_size must be an integer in 1..=10",
    );

    for page_size in [1, 10] {
        let table = json!({
            "tag": "table",
            "page_size": page_size,
            "columns": [{"name": "c0"}],
            "rows": []
        });
        assert!(validate_feishu(&card(body_card(table))).is_ok());
    }
}

#[test]
fn table_rows_must_be_objects_consistent_with_columns() {
    let table = json!({
        "tag": "table",
        "page_size": 1,
        "columns": [{"name": "c0"}]
    });
    assert_single_issue(
        body_card(table),
        "$.body.elements[0].rows",
        "table.rows",
        "table.rows must be an array",
    );

    let table = json!({
        "tag": "table",
        "page_size": 1,
        "columns": [{"name": "c0"}],
        "rows": ["bad"]
    });
    assert_single_issue(
        body_card(table),
        "$.body.elements[0].rows[0]",
        "table.row",
        "table row must be a JSON object",
    );

    let table = json!({
        "tag": "table",
        "page_size": 1,
        "columns": [{"name": "c0"}, {"name": "c1"}],
        "rows": [{"c0": "a"}]
    });
    assert_single_issue(
        body_card(table),
        "$.body.elements[0].rows[0]",
        "table.row",
        "table row is missing column \"c1\"",
    );

    let table = json!({
        "tag": "table",
        "page_size": 1,
        "columns": [{"name": "c0"}],
        "rows": [{"c0": "a", "c9": "b"}]
    });
    assert_single_issue(
        body_card(table),
        "$.body.elements[0].rows[0]",
        "table.row",
        "table row has unknown column \"c9\"",
    );

    assert!(validate_feishu(&card(body_card(valid_table()))).is_ok());
}

#[test]
fn table_cap_is_five_across_the_card() {
    let mut elements: Vec<Value> = (0..5).map(|_| valid_table()).collect();
    assert!(validate_feishu(&card(body_card_many(elements.clone()))).is_ok());

    elements.push(json!({
        "tag": "column_set",
        "columns": [{"tag": "column", "elements": [valid_table()]}]
    }));
    assert_single_issue(
        body_card_many(elements),
        "$",
        "table.count",
        "card has 6 tables (max 5)",
    );
}

#[test]
fn chart_spec_and_type_are_validated() {
    assert_single_issue(
        body_card(json!({"tag": "chart"})),
        "$.body.elements[0].chart_spec",
        "chart",
        "chart.chart_spec must be a JSON object",
    );

    assert_single_issue(
        body_card(json!({"tag": "chart", "chart_spec": []})),
        "$.body.elements[0].chart_spec",
        "chart",
        "chart.chart_spec must be a JSON object",
    );

    assert_single_issue(
        body_card(json!({"tag": "chart", "chart_spec": {"type": "radar"}})),
        "$.body.elements[0].chart_spec.type",
        "chart.type",
        "chart_spec.type must be one of \"bar\", \"line\", \"area\", or \"pie\"",
    );

    assert_single_issue(
        body_card(json!({"tag": "chart", "chart_spec": {}})),
        "$.body.elements[0].chart_spec.type",
        "chart.type",
        "chart_spec.type must be one of \"bar\", \"line\", \"area\", or \"pie\"",
    );

    for chart_type in ["bar", "line", "area", "pie"] {
        let chart = json!({
            "tag": "chart",
            "chart_spec": {"type": chart_type}
        });
        assert!(validate_feishu(&card(body_card(chart))).is_ok());
    }
}

#[test]
fn chart_cap_is_five_across_the_card() {
    let mut elements: Vec<Value> = (0..5)
        .map(|_| json!({"tag": "chart", "chart_spec": {"type": "bar"}}))
        .collect();
    assert!(validate_feishu(&card(body_card_many(elements.clone()))).is_ok());

    elements.push(json!({"tag": "chart", "chart_spec": {"type": "pie"}}));
    assert_single_issue(
        body_card_many(elements),
        "$",
        "chart.count",
        "card has 6 charts (max 5)",
    );
}

#[test]
fn all_checked_in_card_goldens_validate() {
    for name in [
        "card-content.json",
        "card-controls.json",
        "card-form.json",
        "card-fallback.json",
        "card-collision.json",
    ] {
        let value: Value = serde_json::from_str(&read_golden(name)).expect("golden is valid JSON");
        let card = FeishuCard::from_json(value);
        validate_feishu(&card)
            .unwrap_or_else(|errors| panic!("{name} failed validation: {errors}"));
    }
}

#[test]
fn compact_card_size_limit_is_30000_bytes() {
    let huge = body_card(json!({
        "tag": "markdown",
        "content": "x".repeat(30_000)
    }));
    let byte_len = serde_json::to_vec(&huge).expect("card serializes").len();
    assert!(byte_len > 30_000);
    assert_single_issue(
        huge,
        "$",
        "size",
        &format!(
            "card must be at most 30000 bytes when compact-serialized (found {byte_len} bytes)"
        ),
    );

    let small = body_card(json!({
        "tag": "markdown",
        "content": "x".repeat(20_000)
    }));
    assert!(validate_feishu(&card(small)).is_ok());
}

#[test]
fn validation_is_total_and_deterministic_on_arbitrary_json() {
    let values = [
        json!(null),
        json!(true),
        json!(42),
        json!("text"),
        json!([]),
        json!({}),
        json!({"schema": "2.0"}),
        json!({"body": {"elements": [null, 3, "x", []]}}),
        json!({
            "schema": "2.0",
            "config": {"update_multi": true},
            "body": {"elements": [{"tag": "column_set", "columns": [null, {"tag": "column", "elements": [42]}]}]}
        }),
    ];
    for value in values {
        let first_card = FeishuCard::from_json(value.clone());
        let second_card = FeishuCard::from_json(value);
        let first = validate_feishu(&first_card);
        let second = validate_feishu(&second_card);
        assert_eq!(first, second);
        assert!(first.is_err());
    }

    let mut rng = Lcg(0x5eed_u64);
    for _ in 0..250 {
        let value = arbitrary_value(&mut rng, 0);
        let first_card = FeishuCard::from_json(value.clone());
        let second_card = FeishuCard::from_json(value);
        let first = validate_feishu(&first_card);
        let second = validate_feishu(&second_card);
        assert_eq!(first, second);
        assert_eq!(format!("{first:?}"), format!("{second:?}"));
    }
}

#[test]
fn deeply_nested_card_json_is_rejected_without_panicking() {
    let mut value = json!({"tag": "markdown", "content": "x"});
    for _ in 0..100 {
        value = json!({
            "tag": "column_set",
            "columns": [{"tag": "column", "elements": [value]}]
        });
    }
    let errors = errors_for(body_card(value));
    assert!(
        errors
            .iter()
            .any(|issue| issue.rule() == "depth"
                && issue.message() == "card nesting exceeds 64 levels"),
        "{errors:?}"
    );

    let mut object = json!({"tag": "markdown", "content": "x"});
    for _ in 0..200 {
        object = json!({"nested": object});
    }
    let errors = errors_for(body_card(json!({
        "tag": "markdown",
        "content": "x",
        "extra": object
    })));
    assert!(errors.iter().any(|issue| issue.rule() == "depth"));
}

#[test]
fn fallback_text_is_derived_for_cards_built_from_json() {
    let card = FeishuCard::from_json(json!({
        "schema": "2.0",
        "header": {"title": plain_text("## Heading")},
        "body": {"elements": [{"tag": "markdown", "content": "body"}]}
    }));
    assert_eq!(card.fallback_text(), "Heading");

    let from_body = FeishuCard::from_json(json!({
        "schema": "2.0",
        "body": {"elements": [{"tag": "markdown", "content": "- first item"}]}
    }));
    assert_eq!(from_body.fallback_text(), "first item");
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }
}

fn arbitrary_value(rng: &mut Lcg, depth: usize) -> Value {
    if depth >= 4 {
        return match rng.next() % 4 {
            0 => Value::Null,
            1 => json!(rng.next() % 1000),
            2 => json!(format!("v{}", rng.next() % 100)),
            _ => json!(rng.next() % 2 == 0),
        };
    }
    match rng.next() % 8 {
        0 => Value::Null,
        1 => json!(rng.next() % 1000),
        2 => json!(format!("v{}", rng.next() % 100)),
        3 => json!(rng.next() % 2 == 0),
        4 => {
            let len = (rng.next() % 4) as usize;
            Value::Array((0..len).map(|_| arbitrary_value(rng, depth + 1)).collect())
        }
        5 => {
            let keys = [
                "schema", "config", "header", "body", "elements", "tag", "name", "content",
            ];
            let mut map = serde_json::Map::new();
            let len = (rng.next() % 4) as usize;
            for _ in 0..len {
                let key = keys[(rng.next() as usize) % keys.len()];
                map.insert(key.to_owned(), arbitrary_value(rng, depth + 1));
            }
            Value::Object(map)
        }
        6 => {
            let tags = [
                "markdown",
                "div",
                "column_set",
                "column",
                "form",
                "input",
                "table",
                "chart",
                "button",
                "plain_text",
            ];
            let mut map = serde_json::Map::new();
            map.insert(
                "tag".to_owned(),
                json!(tags[(rng.next() as usize) % tags.len()]),
            );
            let len = (rng.next() % 4) as usize;
            for _ in 0..len {
                map.insert(
                    format!("k{}", rng.next() % 10),
                    arbitrary_value(rng, depth + 1),
                );
            }
            Value::Object(map)
        }
        _ => json!({"tag": "markdown", "content": format!("c{}", rng.next() % 100)}),
    }
}

#[test]
fn plain_text_path_identity_cannot_be_aliased_by_crafted_keys() {
    let aliased_header = json!({
        "schema": "2.0",
        "config": {"update_multi": true},
        "header": {"title": {"tag": "plain_text", "content": "T"}},
        "body": {"elements": [{"tag": "markdown", "content": "x"}]},
        "header.title": {"tag": "plain_text", "content": "evil"}
    });
    assert_single_issue(
        aliased_header.clone(),
        "$[\"header.title\"]",
        "plain_text",
        "plain_text is only allowed in text objects",
    );

    let mut header_only = aliased_header;
    header_only
        .as_object_mut()
        .expect("object")
        .remove("header.title")
        .expect("alias key");
    assert!(validate_feishu(&card(header_only)).is_ok());

    let aliased_div = json!({
        "schema": "2.0",
        "config": {"update_multi": true},
        "body": {
            "elements": [{
                "tag": "div",
                "text": {"tag": "plain_text", "content": "ok"}
            }]
        },
        "body.elements[0].text": {"tag": "plain_text", "content": "evil"}
    });
    assert_single_issue(
        aliased_div,
        "$[\"body.elements[0].text\"]",
        "plain_text",
        "plain_text is only allowed in text objects",
    );
}
