//! Public-API tests for incremental statement merging (`language.md` §7).

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::parser::{merge_statements, parse};
use crabui::value::Value;

fn statement_names(source: &str, library: &crabui::ValidatedLibrary) -> Vec<String> {
    parse(source, library)
        .statements()
        .iter()
        .map(|statement| statement.name().to_owned())
        .collect()
}

#[test]
fn merge_replaces_existing_statements_in_place_and_appends_new_names() {
    let library = load_validated_library();
    let current = "root = Stack([a, b]) // page root\na = Text(\"A\")\nb = Text(\"B\")\n";
    let patch = "root = Stack([a, b, c])\na = Text(\"A2\")\nc = Text(\"C\")\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        result.merged_source(),
        "root = Stack([a, b, c]) // page root\na = Text(\"A2\")\nb = Text(\"B\")\nc = Text(\"C\")\n"
    );
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "a", "b", "c"]
    );
    assert_eq!(
        result
            .statements()
            .iter()
            .map(|statement| statement.name().to_owned())
            .collect::<Vec<_>>(),
        ["root", "a", "b", "c"]
    );
    assert_eq!(
        result.diagnostics(),
        parse(result.merged_source(), &library).diagnostics()
    );
}

#[test]
fn merge_keeps_unmatched_names_and_preserves_multiline_formatting() {
    let library = load_validated_library();
    let current = "root = Stack([a, title])\n  a = Text(\"A\")\ntitle = $open\n  ? \"Open\"\n  : \"Closed\"\n";
    let patch = "$open = true\n";

    let result = merge_statements(current, patch, &library);
    assert!(
        result.merged_source().contains("  a = Text(\"A\")\n"),
        "untouched indentation must be preserved: {:?}",
        result.merged_source()
    );
    assert!(
        result
            .merged_source()
            .contains("title = $open\n  ? \"Open\"\n  : \"Closed\"\n"),
        "multiline statement text must be preserved: {:?}",
        result.merged_source()
    );
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "a", "title", "$open"]
    );
}

#[test]
fn merge_deletes_statements_on_top_level_literal_null_including_state() {
    let library = load_validated_library();
    let current = "root = Stack([a])\n$x = 1\na = Text(\"A\")\nignore = Text(\"Gone\")\n";
    let patch = "$x = null\nignore = null\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        result.merged_source(),
        "root = Stack([a])\na = Text(\"A\")\n"
    );
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "a"]
    );
    assert!(result.program().state_defaults().is_empty());
}

#[test]
fn merge_treats_computed_null_expressions_as_bindings_not_deletions() {
    let library = load_validated_library();
    let current = "root = Stack([])\nx = Text(\"old\")\n";
    let patch = "x = null == null\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "x"]
    );
    let x = result
        .program()
        .statements()
        .iter()
        .find(|statement| statement.name() == "x")
        .expect("x statement");
    assert_eq!(x.kind(), crabui::StatementKind::Value);
}

#[test]
fn merge_extracts_fenced_patch_and_ignores_reply_prose() {
    let library = load_validated_library();
    let current = "root = Stack([a, b])\na = Text(\"A\")\nb = Text(\"B\")\n";
    let patch =
        "Sure! I changed a.\n```openui\na = Text(\"A2\")\n```\nLet me know if you want more.\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        result.merged_source(),
        "root = Stack([a, b])\na = Text(\"A2\")\nb = Text(\"B\")\n"
    );
    let root = match result.program().evaluated_tree().root() {
        Some(crabui::parser::Node::Component(root)) => root,
        other => panic!("expected Stack root, got {other:?}"),
    };
    let children = match root.prop("children") {
        Some(crabui::parser::Node::Array(children)) => children,
        other => panic!("expected children array, got {other:?}"),
    };
    let first_text = match &children[0] {
        crabui::parser::Node::Component(component) => component.prop("text"),
        other => panic!("expected Text component, got {other:?}"),
    };
    assert_eq!(
        first_text,
        Some(&crabui::parser::Node::Value(Value::String("A2".into())))
    );
}

#[test]
fn merge_deleting_absent_name_is_a_no_op_and_keeps_current_formatting() {
    let library = load_validated_library();
    let current = "root = Stack([])   // keep spacing\n";
    let patch = "missing = null\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(result.merged_source(), current);
    assert_eq!(statement_names(result.merged_source(), &library), ["root"]);
}
