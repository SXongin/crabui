//! Public-API tests for the lossless `LibrarySpec` model and `SpecErrors`.

#[allow(dead_code)]
mod common;

use std::error::Error as StdError;

use crabui::library::{LibrarySpec, SpecError, SpecErrors};
use serde_json::{Value, json};

fn fixture_library_value() -> Value {
    let text = common::load_library_text();
    serde_json::from_str(&text).expect("fixture library.json must parse as JSON")
}

fn object_keys(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .expect("value must be an object")
        .keys()
        .map(String::as_str)
        .collect()
}

#[test]
fn fixture_library_parses_losslessly_and_preserves_member_order() {
    let text = common::load_library_text();
    let original = fixture_library_value();
    let spec = LibrarySpec::from_json_str(&text).expect("fixture library must deserialize");

    assert_eq!(spec.id(), Some("fixtures"));
    assert_eq!(spec.version(), Some("1.0.0"));
    assert_eq!(spec.root(), Some("Stack"));
    assert_eq!(spec.schema(), &original["schema"]);
    assert_eq!(spec.component_groups(), None);

    let component_names: Vec<&str> = spec.components().map(|(name, _)| name).collect();
    let expected_components: Vec<&str> = original["components"]
        .as_object()
        .expect("components object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(component_names, expected_components);

    let function_names: Vec<&str> = spec.functions().map(|(name, _)| name).collect();
    assert_eq!(function_names, vec!["Upper"]);
    let action_names: Vec<&str> = spec.actions().map(|(name, _)| name).collect();
    assert_eq!(action_names, vec!["CopyToClipboard"]);

    let input = spec.component("Input").expect("Input component");
    assert_eq!(
        input.signature(),
        "Input(name: string, placeholder?: string, value?: $binding<string>, rules?: {})"
    );
    assert_eq!(input.description(), Some("A text field"));
    assert_eq!(
        spec.function("Upper").expect("Upper").description(),
        Some("The text in upper case")
    );
    assert_eq!(
        spec.action("CopyToClipboard")
            .expect("CopyToClipboard")
            .signature(),
        "CopyToClipboard(text: string)"
    );

    // Raw schema subtrees and every ordered map survive a serialize round trip.
    assert_eq!(
        object_keys(&spec.schema()["properties"]),
        vec![
            "Stack",
            "Card",
            "Text",
            "Tag",
            "Metric",
            "Button",
            "Form",
            "Input",
            "Select",
            "SelectItem",
            "Table",
            "Col",
        ]
    );
    let stack_props = object_keys(&spec.schema()["$defs"]["Button"]["properties"]);
    assert_eq!(stack_props, vec!["label", "action", "variant", "share"]);
    assert_eq!(
        serde_json::to_string(&spec).expect("serialize spec"),
        serde_json::to_string(&original).expect("serialize original")
    );

    let reparsed = LibrarySpec::from_json_value(original.clone()).expect("fixture value");
    assert_eq!(reparsed, spec);
}

#[test]
fn component_groups_entries_are_ordered_and_lossless() {
    let original: Value = serde_json::from_str(
        r#"{
            "schema": {"type": "object", "x-extension": {"keep": true}},
            "components": {
                "Card": {"signature": "Card()", "description": "A card"},
                "Text": {"signature": "Text()"}
            },
            "componentGroups": [
                {"name": "Layout", "components": ["Card"], "notes": ["First", "Second"]},
                {"name": "Content", "components": ["Text"]}
            ]
        }"#,
    )
    .expect("valid test JSON");
    let spec = LibrarySpec::from_json_value(original.clone()).expect("spec must deserialize");

    assert_eq!(spec.id(), None);
    assert_eq!(spec.version(), None);
    assert_eq!(spec.root(), None);
    assert_eq!(spec.functions().count(), 0);
    assert_eq!(spec.actions().count(), 0);
    assert_eq!(spec.schema()["x-extension"]["keep"], true);

    let groups = spec.component_groups().expect("component groups");
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].name(), "Layout");
    assert_eq!(groups[0].components(), &["Card".to_owned()]);
    assert_eq!(
        groups[0].notes(),
        Some(["First".to_owned(), "Second".to_owned()].as_slice())
    );
    assert_eq!(groups[1].name(), "Content");
    assert_eq!(groups[1].components(), &["Text".to_owned()]);
    assert_eq!(groups[1].notes(), None);

    let text = spec.component("Text").expect("Text");
    assert_eq!(text.signature(), "Text()");
    assert_eq!(text.description(), None);
    assert_eq!(spec.component("Missing"), None);
    assert_eq!(spec.function("Missing"), None);
    assert_eq!(spec.action("Missing"), None);

    // Absent `functions`/`actions` stay absent; original member order is kept.
    assert_eq!(
        serde_json::to_string(&spec).expect("serialize spec"),
        serde_json::to_string(&original).expect("serialize original")
    );
}

#[test]
fn reordered_top_level_and_entry_members_round_trip_in_source_order() {
    let input = r##"{
        "components": {
            "Card": {"description": "A card", "signature": "Card()"},
            "Text": {"signature": "Text()", "description": "Text"}
        },
        "componentGroups": [
            {"notes": ["Note"], "components": ["Card"], "name": "Layout"}
        ],
        "schema": {
            "properties": {"Card": {"$ref": "#/$defs/Card"}},
            "$defs": {"Card": {"type": "object", "properties": {}}}
        },
        "functions": {"Fmt": {"description": "Format", "signature": "Fmt()"}},
        "actions": {"Copy": {"description": "Copy", "signature": "Copy()"}},
        "root": "Card",
        "version": "1.0.0",
        "id": "reordered"
    }"##;
    let original: Value = serde_json::from_str(input).expect("valid test JSON");
    let spec = LibrarySpec::from_json_str(input).expect("reordered spec must deserialize");

    assert_eq!(spec.id(), Some("reordered"));
    assert_eq!(spec.version(), Some("1.0.0"));
    assert_eq!(spec.root(), Some("Card"));
    assert_eq!(
        spec.component("Card").expect("Card").description(),
        Some("A card")
    );
    assert_eq!(spec.component("Card").expect("Card").signature(), "Card()");
    let groups = spec.component_groups().expect("groups");
    assert_eq!(groups[0].notes(), Some(["Note".to_owned()].as_slice()));

    let expected = serde_json::to_string(&original).expect("serialize original");
    let serialized = serde_json::to_string(&spec).expect("serialize spec");
    assert_eq!(serialized, expected);
    let round_tripped: Value = serde_json::from_str(&serialized).expect("parse serialized");
    assert_eq!(
        object_keys(&round_tripped),
        vec![
            "components",
            "componentGroups",
            "schema",
            "functions",
            "actions",
            "root",
            "version",
            "id",
        ]
    );
    assert_eq!(
        object_keys(&round_tripped["components"]["Card"]),
        vec!["description", "signature"]
    );
    assert_eq!(
        object_keys(&round_tripped["componentGroups"][0]),
        vec!["notes", "components", "name"]
    );
    assert_eq!(
        object_keys(&round_tripped["functions"]["Fmt"]),
        vec!["description", "signature"]
    );
    assert_eq!(
        object_keys(&round_tripped["actions"]["Copy"]),
        vec!["description", "signature"]
    );

    let from_value = LibrarySpec::from_json_value(original).expect("reordered value");
    assert_eq!(from_value, spec);
    assert_eq!(
        serde_json::to_string(&from_value).expect("serialize value"),
        serialized
    );
}

#[test]
fn invalid_json_and_shape_failures_report_json_pointer_paths() {
    let invalid_json = LibrarySpec::from_json_str("{ not json").expect_err("syntax error");
    assert_eq!(invalid_json.len(), 1);
    let error = invalid_json.iter().next().expect("one error");
    assert_eq!(error.code(), "invalid-json");
    assert_eq!(error.path(), "");

    let trailing = LibrarySpec::from_json_str(r#"{"schema":{},"components":{}} trailing"#)
        .expect_err("trailing content");
    assert_eq!(
        trailing.iter().next().expect("error").code(),
        "invalid-json"
    );

    let missing_field = LibrarySpec::from_json_str(r#"{"components":{}}"#)
        .expect_err("missing schema must fail shape");
    let error = missing_field.iter().next().expect("error");
    assert_eq!(error.code(), "invalid-shape");
    assert_eq!(error.path(), "");
    assert!(error.message().contains("schema"), "{}", error.message());

    let unknown_spec_field =
        LibrarySpec::from_json_str(r#"{"schema":{},"components":{},"extra":true}"#)
            .expect_err("unknown spec field");
    let error = unknown_spec_field.iter().next().expect("error");
    assert_eq!(error.code(), "invalid-shape");
    assert_eq!(error.path(), "/extra");
    assert!(error.message().contains("extra"), "{}", error.message());

    let unknown_entry_field = LibrarySpec::from_json_str(
        r#"{"schema":{},"components":{"Button":{"signature":"Button()","extra":1}}}"#,
    )
    .expect_err("unknown entry field");
    let error = unknown_entry_field.iter().next().expect("error");
    assert_eq!(error.code(), "invalid-shape");
    assert_eq!(error.path(), "/components/Button/extra");
    assert!(error.message().contains("extra"), "{}", error.message());

    let wrong_entry_type =
        LibrarySpec::from_json_str(r#"{"schema":{},"components":{"Button":{"signature":5}}}"#)
            .expect_err("wrong signature type");
    let error = wrong_entry_type.iter().next().expect("error");
    assert_eq!(error.code(), "invalid-shape");
    assert_eq!(error.path(), "/components/Button/signature");

    let unknown_group_field = LibrarySpec::from_json_str(
        r#"{"schema":{},"components":{},"componentGroups":[{"name":"G","components":[],"extra":1}]}"#,
    )
    .expect_err("unknown group field");
    let error = unknown_group_field.iter().next().expect("error");
    assert_eq!(error.code(), "invalid-shape");
    assert_eq!(error.path(), "/componentGroups/0/extra");
    assert!(error.message().contains("extra"), "{}", error.message());

    let wrong_group_member_type = LibrarySpec::from_json_value(json!({
        "schema": {},
        "components": {},
        "componentGroups": [{"name": "G", "components": [1]}]
    }))
    .expect_err("wrong group member type");
    let error = wrong_group_member_type.iter().next().expect("error");
    assert_eq!(error.code(), "invalid-shape");
    assert_eq!(error.path(), "/componentGroups/0/components/0");
}

#[test]
fn json_pointer_paths_escape_tildes_and_slashes() {
    let error = LibrarySpec::from_json_value(json!({
        "schema": {},
        "components": {
            "a/b~c": {"signature": 7}
        }
    }))
    .expect_err("wrong signature type");
    let error = error.iter().next().expect("error");
    assert_eq!(error.code(), "invalid-shape");
    assert_eq!(error.path(), "/components/a~1b~0c/signature");

    let non_object = LibrarySpec::from_json_value(Value::Array(vec![])).expect_err("not object");
    let error = non_object.iter().next().expect("error");
    assert_eq!(error.code(), "invalid-shape");
    assert_eq!(error.path(), "");
}

#[test]
fn spec_errors_implement_display_error_and_debug_contracts() {
    let errors: SpecErrors = LibrarySpec::from_json_value(json!({
        "schema": {},
        "components": {"Button": {"signature": 5}}
    }))
    .expect_err("invalid shape");
    assert!(!errors.is_empty());
    assert_eq!(errors.len(), 1);
    assert_eq!(errors.iter().count(), 1);

    let error: &SpecError = errors.iter().next().expect("error");
    assert_eq!(error.code(), "invalid-shape");
    assert_eq!(error.path(), "/components/Button/signature");
    assert!(!error.message().is_empty());
    assert!(format!("{error}").contains("invalid-shape"));
    assert!(format!("{error}").contains("/components/Button/signature"));
    assert!(format!("{error:?}").contains("SpecError"));
    let _: &dyn StdError = error;

    assert!(format!("{errors}").contains("invalid-shape"));
    assert!(format!("{errors:?}").contains("SpecErrors"));
    let _: &dyn StdError = &errors;

    let clone = errors.clone();
    assert_eq!(clone, errors);
    let collected: Vec<SpecError> = errors.clone().into_errors();
    assert_eq!(collected.len(), 1);
    assert_eq!(collected[0], clone.iter().next().expect("error").clone());
}
