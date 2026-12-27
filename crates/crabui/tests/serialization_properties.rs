//! Deterministic property tests for canonical serialization invariants.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::parser::Node;
use crabui::value::{Number, Object, Value};
use crabui::{parse, serialize, serialize_tree};
use proptest::prelude::*;
use serde_json::json;

fn finite_f64() -> impl Strategy<Value = f64> {
    any::<f64>().prop_filter("finite f64", |value| value.is_finite())
}

fn value_strategy() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        finite_f64().prop_map(|value| Value::Number(Number::new(value).expect("finite"))),
        any::<String>().prop_map(Value::String),
    ];
    leaf.prop_recursive(3, 48, 5, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
            prop::collection::vec((any::<String>(), inner), 0..5).prop_map(|entries| {
                let mut object = Object::new();
                for (key, value) in entries {
                    object.insert(key, value);
                }
                Value::Object(object)
            }),
        ]
    })
}

fn leaf_expression() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("null".to_owned()),
        Just("true".to_owned()),
        Just("false".to_owned()),
        (-10_000i64..10_000).prop_map(|value| value.to_string()),
        any::<String>().prop_map(|text| {
            serde_json::to_string(&text).expect("JSON string literal is valid OpenUI")
        }),
    ]
}

fn expression_strategy() -> impl Strategy<Value = String> {
    leaf_expression().prop_recursive(3, 48, 4, |inner| {
        prop_oneof![
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a} - ({b}))")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("-({a} + {b})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("{a} * {b} + {a}")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a}) == ({b})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a}) && ({b})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a}) || ({b})")),
            inner.clone().prop_map(|a| format!("!({a})")),
            (inner.clone(), inner.clone(), inner.clone())
                .prop_map(|(a, b, c)| format!("({a}) ? ({b}) : ({c})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("[{a}, {b}]")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("{{k: {a}, n: {b}}}")),
        ]
    })
}

fn canonical_value(value: &Value) -> serde_json::Value {
    value.to_json()
}

fn canonical_node(node: &Node) -> serde_json::Value {
    match node {
        Node::Value(value) => {
            if let Value::Array(items) = value {
                serde_json::Value::Array(items.iter().map(canonical_value).collect())
            } else {
                value.to_json()
            }
        }
        Node::Component(component) => {
            let mut props = serde_json::Map::new();
            for prop in component.props() {
                if matches!(prop.value(), Node::Value(Value::Null)) {
                    continue;
                }
                props.insert(prop.name().to_owned(), canonical_node(prop.value()));
            }
            json!({"type": component.component(), "props": serde_json::Value::Object(props)})
        }
        Node::Binding(binding) => json!({"$binding": binding.name()}),
        Node::Action(action) => json!({
            "actions": action.calls().iter().map(|call| json!({
                "action": call.name(),
                "args": call.args().iter().map(canonical_node).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
        Node::Array(items) => serde_json::Value::Array(items.iter().map(canonical_node).collect()),
        Node::Object(entries) => {
            let mut object = serde_json::Map::new();
            for (key, value) in entries {
                object.insert(key.clone(), canonical_node(value));
            }
            serde_json::Value::Object(object)
        }
        _ => serde_json::Value::Null,
    }
}

fn canonical_root(snapshot: &crabui::ProgramSnapshot) -> serde_json::Value {
    snapshot
        .evaluated_tree()
        .root()
        .map(canonical_node)
        .unwrap_or(serde_json::Value::Null)
}

proptest! {
    #[test]
    fn generated_grouped_expressions_roundtrip_equal_evaluated_root(
        left in expression_strategy(),
        right in expression_strategy(),
    ) {
        let library = load_validated_library();
        let source = format!(
            "$state = {left}\nroot = Stack([Table([Col(\"v\", [{left}, {right}])])])\n"
        );
        let snapshot = parse(&source, &library);
        let serialized = serialize(&snapshot, &library);
        let repeat = serialize(&snapshot, &library);
        prop_assert_eq!(&serialized, &repeat);
        let reparsed = parse(&serialized, &library);
        prop_assert_eq!(canonical_root(&reparsed), canonical_root(&snapshot));
        prop_assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
    }

    #[test]
    fn arbitrary_state_values_serialize_to_canonical_source(value in value_strategy()) {
        let library = load_validated_library();
        let literal = serde_json::to_string(&value).expect("value JSON");
        let source = format!("$state = {literal}\nroot = Stack([Text(\"ok\")])\n");
        let snapshot = parse(&source, &library);
        let serialized = serialize(&snapshot, &library);
        prop_assert_eq!(serialize_tree(
            snapshot.evaluated_tree(),
            snapshot.state_defaults(),
            &library
        ), serialized.clone());
        let reparsed = parse(&serialized, &library);
        prop_assert_eq!(reparsed.evaluated_tree().root(), snapshot.evaluated_tree().root());
        prop_assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
        prop_assert_eq!(&serialized, &serialize(&snapshot, &library));
    }

    #[test]
    fn arbitrary_source_serialization_is_total_deterministic_and_root_preserving(
        source in any::<String>(),
    ) {
        let library = load_validated_library();
        let snapshot = parse(&source, &library);
        let serialized = serialize(&snapshot, &library);
        prop_assert_eq!(&serialized, &serialize(&snapshot, &library));
        let reparsed = parse(&serialized, &library);
        prop_assert_eq!(canonical_root(&reparsed), canonical_root(&snapshot));
        prop_assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
        for line in serialized.lines() {
            prop_assert!(!line.starts_with("Query("));
            prop_assert!(!line.starts_with("Mutation("));
        }
    }
}

proptest! {
    #[test]
    fn optional_prop_trimming_state_order_and_query_omission_roundtrip(
        has_placeholder in any::<bool>(),
        has_value in any::<bool>(),
        has_rules in any::<bool>(),
        state_values in proptest::collection::vec(any::<i16>(), 0..4),
        rule_key in "[a-z][a-z0-9_]{0,6}",
    ) {
        let library = load_validated_library();
        let mut args = vec!["\"q\"".to_owned()];
        let mut placeholder = "null".to_owned();
        if has_placeholder {
            placeholder = "\"P\"".to_owned();
        }
        let value = if has_value { "$v" } else { "null" };
        let rules = if has_rules {
            format!("{{{rule_key}: true}}")
        } else {
            "null".to_owned()
        };
        args.push(placeholder);
        args.push(value.to_owned());
        args.push(rules);
        // Deliberately present all positions; trailing optional nulls must trim.
        let field = format!("field = Input({})\n", args.join(", "));

        let mut source = String::from("$v = \"v\"\n");
        let state_names = ["$a", "$b", "$c"];
        for (index, value) in state_values.iter().enumerate() {
            source.push_str(&format!("{} = {value}\n", state_names[index]));
        }
        source.push_str("root = Stack([field])\n");
        source.push_str(&field);
        source.push_str("result = Query(\"fetch\", {a: $a}, {rows: []})\n");
        source.push_str("submit = Mutation(\"save\", {b: $b})\n");

        let snapshot = parse(&source, &library);
        let serialized = serialize(&snapshot, &library);
        let lines: Vec<&str> = serialized.lines().collect();
        prop_assert_eq!(lines.first().map(|line| line.starts_with("root = ")), Some(true));
        prop_assert!(!serialized.contains("Query("));
        prop_assert!(!serialized.contains("Mutation("));
        prop_assert!(!lines.iter().any(|line| line.ends_with(", null)")));

        let state_lines: Vec<&str> = lines
            .iter()
            .copied()
            .filter(|line| line.starts_with('$'))
            .collect();
        let expected_state_names: Vec<String> = snapshot
            .state_defaults()
            .keys()
            .map(|name| format!("{name} ="))
            .collect();
        prop_assert_eq!(
            state_lines
                .iter()
                .map(|line| line.split_once(' ').expect("state separator").0.to_owned() + " =")
                .collect::<Vec<_>>(),
            expected_state_names
        );
        let first_state = lines
            .iter()
            .position(|line| line.starts_with('$'))
            .unwrap_or(lines.len());
        prop_assert!(lines[..first_state].iter().all(|line| !line.starts_with('$')));

        let reparsed = parse(&serialized, &library);
        prop_assert_eq!(canonical_root(&reparsed), canonical_root(&snapshot));
        prop_assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
    }
}

fn collect_component_paths(node: &Node, paths: &mut Vec<String>) {
    match node {
        Node::Component(component) => {
            paths.push(component.path().as_str().to_owned());
            for prop in component.props() {
                collect_component_paths(prop.value(), paths);
            }
        }
        Node::Array(items) => {
            for item in items {
                collect_component_paths(item, paths);
            }
        }
        Node::Object(entries) => {
            for (_, value) in entries {
                collect_component_paths(value, paths);
            }
        }
        Node::Action(action) => {
            for call in action.calls() {
                for argument in call.args() {
                    collect_component_paths(argument, paths);
                }
            }
        }
        Node::Value(_) | Node::Binding(_) => {}
        _ => {}
    }
}

proptest! {
    #[test]
    fn named_components_in_object_entries_roundtrip_with_unique_paths(
        left_text in any::<String>(),
        right_text in any::<String>(),
        top_text in any::<String>(),
        nested in any::<bool>(),
        each_len in 0usize..4,
    ) {
        let library = load_validated_library();
        let left_literal = serde_json::to_string(&left_text).expect("JSON string literal");
        let right_literal = serde_json::to_string(&right_text).expect("JSON string literal");
        let top_literal = serde_json::to_string(&top_text).expect("JSON string literal");
        let data = if nested {
            "{outer: {a: left, b: right}, list: [top, left]}".to_owned()
        } else {
            "{a: left, b: right}".to_owned()
        };
        let items = (0..each_len)
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let source = format!(
            "items = [{items}]\nleft = Text({left_literal})\nright = Text({right_literal})\ntop = Text({top_literal})\ncard = Text(\"card\")\nroot = Table([Col(\"h\", [{data}, @Each(items, \"item\", {{card: card, right: right}})])])\n"
        );
        let snapshot = parse(&source, &library);
        let mut paths = Vec::new();
        if let Some(root) = snapshot.evaluated_tree().root() {
            collect_component_paths(root, &mut paths);
        }
        let unique: std::collections::HashSet<&str> =
            paths.iter().map(String::as_str).collect();
        prop_assert_eq!(paths.len(), unique.len(), "duplicate paths: {:?}", paths);

        let serialized = serialize(&snapshot, &library);
        prop_assert_eq!(&serialized, &serialize(&snapshot, &library));
        let reparsed = parse(&serialized, &library);
        prop_assert_eq!(canonical_root(&reparsed), canonical_root(&snapshot));
        prop_assert_eq!(reparsed.evaluated_tree().root(), snapshot.evaluated_tree().root());
        prop_assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
        let names: Vec<&str> = reparsed
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect();
        let unique_names: std::collections::HashSet<&str> = names.iter().copied().collect();
        prop_assert_eq!(unique_names.len(), names.len());
    }
}
