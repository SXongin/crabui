//! Public-API tests for canonical program serialization.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::parser::{ComponentInstance, Node};
use crabui::{parse, serialize};

fn as_component(node: &Node) -> &ComponentInstance {
    match node {
        Node::Component(component) => component,
        other => panic!("expected component node, got {other:?}"),
    }
}

fn statement_names(snapshot: &crabui::ProgramSnapshot) -> Vec<&str> {
    snapshot
        .statements()
        .iter()
        .map(|statement| statement.name())
        .collect()
}

#[test]
fn roundtrip_tree_emits_entry_first_and_children_before_parents() {
    let library = load_validated_library();
    let source = "root = Stack([header, Card(\"Details\", [Text(\"Body\", \"body\"), Tag(\"new\", \"green\")])], \"column\")\nheader = Text(\"Title\", \"heading\")\n";
    let snapshot = parse(source, &library);
    let serialized = serialize(&snapshot, &library);
    assert!(
        serialized.starts_with("root = Stack("),
        "entry statement must come first: {serialized}"
    );

    let reparsed = parse(&serialized, &library);
    assert_eq!(
        statement_names(&reparsed),
        ["root", "header"],
        "serialized source: {serialized}"
    );
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    assert!(matches!(
        reparsed.evaluated_tree().root(),
        Some(Node::Component(component)) if component.component() == "Stack"
    ));

    let nested = parse(
        "root = Stack([card])\ncard = Card(\"C\", [leaf])\nleaf = Text(\"L\")\n",
        &library,
    );
    let nested_serialized = serialize(&nested, &library);
    let nested_reparsed = parse(&nested_serialized, &library);
    assert_eq!(
        statement_names(&nested_reparsed),
        ["root", "leaf", "card"],
        "children must precede parents after the entry: {nested_serialized}"
    );
    assert_eq!(
        nested_reparsed.evaluated_tree().root(),
        nested.evaluated_tree().root(),
        "serialized source: {nested_serialized}"
    );
    let root = as_component(nested_reparsed.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
}
