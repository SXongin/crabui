//! Public-API tests for OpenUI 1.0 expression and value evaluation.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::diagnostics::codes;
use crabui::parser::{ComponentInstance, Node, parse, parse_with};
use crabui::value::{Number, Value};
use crabui::{Limits, ValidatedLibrary};

fn as_component(node: &Node) -> &ComponentInstance {
    match node {
        Node::Component(component) => component,
        other => panic!("expected component node, got {other:?}"),
    }
}

/// Evaluates each expression as an element of a `Col` data array and returns
/// the evaluated element nodes.
fn eval_expressions(expressions: &[&str], library: &ValidatedLibrary) -> Vec<Node> {
    let elements = expressions.join(", ");
    let source = format!("root = Stack([Table([Col(\"v\", [{elements}])])])\n");
    let snapshot = parse(&source, library);
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::PARSE_FAILED),
        "parse failed for {source}: {:?}",
        snapshot.diagnostics()
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let table = as_component(&root.children()[0]);
    let columns = match table.prop("columns").expect("columns prop") {
        Node::Array(columns) => columns,
        other => panic!("expected columns array, got {other:?}"),
    };
    let col = as_component(&columns[0]);
    match col.prop("data").expect("data prop") {
        Node::Array(items) => items.clone(),
        other => panic!("expected data array, got {other:?}"),
    }
}

fn eval_value(expression: &str, library: &ValidatedLibrary) -> Node {
    let mut values = eval_expressions(&[expression], library);
    assert_eq!(
        values.len(),
        1,
        "expression {expression} should yield one value"
    );
    values.remove(0)
}

fn number(value: f64) -> Node {
    Node::Value(Value::Number(Number::new(value).expect("finite")))
}

#[test]
fn operator_precedence_associativity_and_grouping_match_openui() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "1 + 2 * 3 - 4 / 2",
            "-2 * -3",
            "7 % 4",
            "10 - 2 - 3",
            "2 > 1 == true",
            "!!\"x\" && \"ok\"",
            "1 || 2 && 0",
            "(1 + 2) * 3",
            "1 - (2 - 3)",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            number(5.0),
            number(6.0),
            number(3.0),
            number(5.0),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::String("ok".to_owned())),
            number(1.0),
            number(9.0),
            number(2.0),
        ]
    );
}

#[test]
fn ecma_coercion_loose_equality_and_arithmetic_semantics_match_openui() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "\"5\" * 2",
            "\"abc\" * 2",
            "true + 1",
            "null + 1",
            "\"a\" + null",
            "5 == \"5\"",
            "\"\" == 0",
            "null == 0",
            "7 / 0",
            "7 % 0",
            "\"a\" + 1",
            "1 + 2 + \"x\"",
            "null || \"fallback\"",
            "0 && \"no\"",
            "!0",
            "-\"3\"",
            "3 >= \"3\"",
            "true == 1",
            "false == 0",
            "null == null",
            "\"abc\" == 0",
            "\" \" == 0",
            "![]",
            "!{}",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            number(10.0),
            number(0.0),
            number(2.0),
            number(1.0),
            Node::Value(Value::String("a".to_owned())),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(false)),
            number(0.0),
            number(0.0),
            Node::Value(Value::String("a1".to_owned())),
            Node::Value(Value::String("3x".to_owned())),
            Node::Value(Value::String("fallback".to_owned())),
            number(0.0),
            Node::Value(Value::Bool(true)),
            number(-3.0),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(false)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(false)),
            Node::Value(Value::Bool(false)),
        ]
    );
}

#[test]
fn arithmetic_collapses_non_finite_results_to_null() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "1e308 * 10",
            "1e308 + 1e308",
            "-\"Infinity\"",
            "1e308 * 10 == null",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            Node::Value(Value::Null),
            Node::Value(Value::Null),
            Node::Value(Value::Null),
            Node::Value(Value::Bool(true)),
        ]
    );
}

#[test]
fn number_to_string_follows_ecma_262_formatting() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "0.1 + \"\"",
            "(0.1 + 0.2) + \"\"",
            "1e21 + \"\"",
            "1e20 + \"\"",
            "1e-7 + \"\"",
            "1e-6 + \"\"",
            "-0 + \"\"",
            "\"x\" + true",
            "\"x\" + 2.5",
        ],
        &library,
    );
    let expected_strings = [
        "0.1",
        "0.30000000000000004",
        "1e+21",
        "100000000000000000000",
        "1e-7",
        "0.000001",
        "0",
        "xtrue",
        "x2.5",
    ];
    assert_eq!(
        values,
        expected_strings
            .iter()
            .map(|text| Node::Value(Value::String((*text).to_owned())))
            .collect::<Vec<_>>()
    );
}

#[test]
fn ternary_chooses_branch_by_truthiness_and_is_right_associative() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "true ? \"yes\" : \"no\"",
            "false ? 1 : true ? 2 : 3",
            "\"\" ? 1 : 2",
            "[] ? 3 : 4",
            "null ? 5 : 6",
            "0 ? 7 : 8",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            Node::Value(Value::String("yes".to_owned())),
            number(2.0),
            number(2.0),
            number(3.0),
            number(6.0),
            number(8.0),
        ]
    );
}

#[test]
fn nested_state_coercion_matches_fixture_program() {
    let library = load_validated_library();
    let source = "root = Stack([Table([c, o])])\nc = Col(\"coerce\", [\"5\" * 2, \"abc\" * 2, true + 1, null + 1, \"a\" + null, 5 == \"5\", \"\" == 0, null == 0])\no = Col(\"op\", [7 / 0, 7 % 0, \"a\" + 1, 1 + 2 + \"x\", $u || \"fallback\", 0 && \"no\", !0, -\"3\", 3 >= \"3\"])\n";
    let snapshot = parse(source, &library);
    assert!(snapshot.evaluated_tree().root().is_some());
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let table = as_component(&root.children()[0]);
    let columns = match table.prop("columns").expect("columns prop") {
        Node::Array(columns) => columns,
        other => panic!("expected columns array, got {other:?}"),
    };
    let first = as_component(&columns[0]);
    let second = as_component(&columns[1]);
    assert_eq!(
        first.prop("data"),
        Some(&Node::Array(vec![
            number(10.0),
            number(0.0),
            number(2.0),
            number(1.0),
            Node::Value(Value::String("a".to_owned())),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(false)),
        ]))
    );
    assert_eq!(
        second.prop("data"),
        Some(&Node::Array(vec![
            number(0.0),
            number(0.0),
            Node::Value(Value::String("a1".to_owned())),
            Node::Value(Value::String("3x".to_owned())),
            Node::Value(Value::String("fallback".to_owned())),
            number(0.0),
            Node::Value(Value::Bool(true)),
            number(-3.0),
            Node::Value(Value::Bool(true)),
        ]))
    );
    assert_eq!(snapshot.state_defaults().get("$u"), Some(&Value::Null));
}

#[test]
fn evaluation_program_with_limits_parses_deterministically() {
    let library = load_validated_library();
    let snapshot = parse_with(
        "root = Stack([Col(\"v\", [1 + 2 * 3])])\n",
        &library,
        &Limits::default(),
    );
    let repeat = parse_with(
        "root = Stack([Col(\"v\", [1 + 2 * 3])])\n",
        &library,
        &Limits::default(),
    );
    assert_eq!(snapshot.evaluated_tree(), repeat.evaluated_tree());
    assert!(eval_value("2 + 2", &library) == number(4.0));
}
