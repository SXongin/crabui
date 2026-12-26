//! Public-API tests for the stateful streaming parser and staged diagnostics.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::parser::{StreamParser, parse};

#[test]
fn stream_parser_accumulates_chunks_and_finish_equals_batch_parse() {
    let library = load_validated_library();
    let mut parser = StreamParser::new(&library);
    assert_eq!(parser.source(), "");

    let first = parser.push("root = Stack([t])\nt = Te");
    assert_eq!(parser.source(), "root = Stack([t])\nt = Te");
    assert!(
        first
            .program()
            .statements()
            .iter()
            .any(|statement| statement.name() == "root")
    );

    let second = parser.push("xt(\"A\")");
    let joined = "root = Stack([t])\nt = Text(\"A\")";
    assert_eq!(parser.source(), joined);
    assert_eq!(
        second
            .program()
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "t"]
    );
    assert!(!second.is_incomplete());
    assert!(!second.has_implicit_close());

    let finished = parser.finish();
    assert_eq!(finished, parse(joined, &library));
}

#[test]
fn pending_tail_implicitly_closes_strings_escapes_and_brackets() {
    let library = load_validated_library();

    let mut string_parser = StreamParser::new(&library);
    let first = string_parser.push("root = Stack([t])\nt = Text(\"a");
    assert!(first.is_incomplete());
    assert!(first.has_implicit_close());
    assert_eq!(
        first
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("a")
    );

    let second = string_parser.push("\\");
    assert!(second.is_incomplete());
    assert!(second.has_implicit_close());
    assert_eq!(
        second
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("a\\")
    );
    let joined = "root = Stack([t])\nt = Text(\"a\\";
    assert_eq!(string_parser.finish(), parse(joined, &library));
    assert_eq!(
        parse(joined, &library)
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("a\\")
    );

    let mut bracket_parser = StreamParser::new(&library);
    let nested = bracket_parser.push("root = Stack([Text(\"A\")");
    assert!(nested.is_incomplete());
    assert!(nested.has_implicit_close());
    assert_eq!(
        nested
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("A")
    );
    let nested_joined = "root = Stack([Text(\"A\")";
    assert_eq!(bracket_parser.finish(), parse(nested_joined, &library));
}

fn root_text(node: &crabui::parser::Node) -> String {
    let crabui::parser::Node::Component(root) = node else {
        panic!("expected component root, got {node:?}");
    };
    let crabui::parser::Node::Array(children) = root.prop("children").expect("children prop") else {
        panic!("expected children array");
    };
    let crabui::parser::Node::Component(child) = &children[0] else {
        panic!("expected component child");
    };
    match child.prop("text") {
        Some(crabui::parser::Node::Value(crabui::value::Value::String(text))) => text.clone(),
        other => panic!("expected text prop, got {other:?}"),
    }
}
