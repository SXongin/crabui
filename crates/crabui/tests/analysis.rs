//! Public-API tests for OpenUI 1.0 program analysis and component validation.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::diagnostics::codes;
use crabui::parser::{ComponentInstance, Node, parse};
use crabui::value::Value;

fn as_component(node: &Node) -> &ComponentInstance {
    match node {
        Node::Component(component) => component,
        other => panic!("expected component node, got {other:?}"),
    }
}

#[test]
fn inline_reserved_reports_only_in_value_positions_and_evaluates_to_nothing() {
    let library = load_validated_library();

    let inline_array = parse(
        "root = Stack([Text(\"a\"), Query(\"listTickets\", {}, {})])\n",
        &library,
    );
    let root = as_component(inline_array.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
    let diagnostic = inline_array
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::INLINE_RESERVED)
        .expect("inline-reserved diagnostic");
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Parser);
    assert_eq!(diagnostic.statement_id(), Some("root"));
    assert_eq!(diagnostic.severity(), None);

    let inline_mutation = parse(
        "root = Stack([Text(\"a\"), Mutation(\"create\", {})])\n",
        &library,
    );
    let root = as_component(inline_mutation.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
    assert!(
        inline_mutation
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::INLINE_RESERVED
                && diagnostic.statement_id() == Some("root"))
    );

    let computed = parse(
        "root = Stack([Text(Query(\"listTickets\", {}, {}) == null ? \"null\" : \"other\")])\n",
        &library,
    );
    assert!(
        computed
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::INLINE_RESERVED)
    );
    let root = as_component(computed.evaluated_tree().root().expect("root"));
    let text = as_component(&root.children()[0]);
    assert_eq!(
        text.prop("text"),
        Some(&Node::Value(Value::String("null".to_owned())))
    );

    let whole_statement = parse(
        "data = Query(\"listTickets\", {}, {rows: []})\nroot = Stack([])\n",
        &library,
    );
    assert!(
        whole_statement
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::INLINE_RESERVED)
    );
    assert_eq!(
        whole_statement
            .statements()
            .iter()
            .find(|statement| statement.name() == "data")
            .expect("data statement")
            .kind(),
        crabui::StatementKind::Query
    );
}

#[test]
fn unknown_function_reports_diagnostic_and_keeps_statement() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([t])\nt = Text(@Nope(1) == null ? \"was null\" : \"not null\")\n",
        &library,
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let text = as_component(&root.children()[0]);
    assert_eq!(
        text.prop("text"),
        Some(&Node::Value(Value::String("was null".to_owned())))
    );
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::UNKNOWN_FUNCTION)
        .expect("unknown-function diagnostic");
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Parser);
    assert_eq!(diagnostic.statement_id(), Some("t"));
    assert_eq!(diagnostic.severity(), None);
    assert!(
        diagnostic
            .hint()
            .is_some_and(|hint| hint.contains("Available functions")),
        "unknown-function hint should list available names: {:?}",
        diagnostic.hint()
    );

    let known = parse(
        "root = Stack([Text(@Upper($value) == null ? \"known\" : \"known\")])\n$value = \"x\"\ngo = Action([@Set($value, \"y\"), @Reset($value), @ToAssistant(\"done\"), @OpenUrl(\"https://example.com\")])\n",
        &library,
    );
    assert!(
        known
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::UNKNOWN_FUNCTION),
        "known built-ins, actions, and declared custom functions must not be unknown: {:?}",
        known.diagnostics()
    );
}
