//! Deterministic property tests for custom-function returns, errors, and
//! registry determinism.

#![allow(dead_code)]

mod common;

use common::load_validated_library;
use crabui::diagnostics::codes;
use crabui::parser::{Node, parse_with_functions};
use crabui::value::Value;
use crabui::{CustomFunctionError, CustomFunctions, DiagnosticSource, Object};
use proptest::prelude::*;

fn leaf_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-1_000_000i64..1_000_000).prop_map(|value| Value::from_f64(value as f64)),
        "[a-zA-Z0-9_ -]{0,12}".prop_map(Value::String),
    ]
}

fn value_strategy() -> impl Strategy<Value = Value> {
    leaf_value().prop_recursive(2, 24, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            prop::collection::vec(("[a-z]{1,4}", inner), 0..4).prop_map(|entries| {
                let mut object = Object::new();
                for (key, value) in entries {
                    object.insert(key, value);
                }
                Value::Object(object)
            }),
        ]
    })
}

fn text_of(snapshot: &crabui::ProgramSnapshot) -> Option<&str> {
    let root = match snapshot.evaluated_tree().root()? {
        Node::Component(component) => component,
        _ => return None,
    };
    let child = root.children().first()?;
    let component = match child {
        Node::Component(component) => component,
        _ => return None,
    };
    match component.prop("text")? {
        Node::Value(Value::String(text)) => Some(text),
        _ => None,
    }
}

proptest! {
    #[test]
    fn arbitrary_function_returns_and_errors_are_contained_and_deterministic(
        succeeds in any::<bool>(),
        returned in value_strategy(),
        message in "[a-zA-Z0-9 _-]{0,16}",
    ) {
        let library = load_validated_library();
        let mut functions = CustomFunctions::new();
        let returned_for_call = returned.clone();
        let message_for_call = message.clone();
        functions.insert(
            "Upper",
            move |_args: &[Value]| -> Result<Value, CustomFunctionError> {
                if succeeds {
                    Ok(returned_for_call.clone())
                } else {
                    Err(CustomFunctionError::new(message_for_call.clone()))
                }
            },
        );
        let source = "$v = @Upper(\"hi\")\nroot = Stack([Text(\"ok\")])\n";
        let first = parse_with_functions(source, &library, &functions);
        let second = parse_with_functions(source, &library, &functions);
        prop_assert_eq!(&first, &second);
        prop_assert_eq!(text_of(&first), Some("ok"));

        let valid_return = succeeds && matches!(returned, Value::String(_));
        if valid_return {
            prop_assert_eq!(first.state_defaults().get("$v"), Some(&returned));
            prop_assert!(
                first
                    .diagnostics()
                    .iter()
                    .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
            );
        } else {
            prop_assert_eq!(first.state_defaults().get("$v"), Some(&Value::Null));
            let runtime_error = first
                .diagnostics()
                .iter()
                .find(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR);
            prop_assert!(runtime_error.is_some());
            if let Some(diagnostic) = runtime_error {
                prop_assert_eq!(diagnostic.source(), DiagnosticSource::Runtime);
                if !succeeds {
                    prop_assert!(diagnostic.message().contains(&message));
                }
            }
        }
    }
}

fn upper_identity(args: &[Value]) -> Result<Value, CustomFunctionError> {
    match args {
        [Value::String(text)] => Ok(Value::String(text.to_uppercase())),
        _ => Err(CustomFunctionError::new("Upper expects one string")),
    }
}

fn constant(name: &'static str) -> impl Fn(&[Value]) -> Result<Value, CustomFunctionError> {
    move |_args: &[Value]| Ok(Value::String(name.to_owned()))
}

fn build_registry(order: &[&str]) -> CustomFunctions {
    let mut functions = CustomFunctions::new();
    for name in order {
        match *name {
            "Alpha" => {
                functions.insert("Alpha", constant("alpha"));
            }
            "Upper" => {
                functions.insert("Upper", upper_identity as fn(&[Value]) -> _);
            }
            "Zeta" => {
                functions.insert("Zeta", constant("zeta"));
            }
            other => panic!("unexpected function name {other}"),
        }
    }
    functions
}

proptest! {
    #[test]
    fn registry_construction_order_is_deterministic(
        include_alpha in any::<bool>(),
        include_zeta in any::<bool>(),
    ) {
        let mut order = vec!["Upper"];
        if include_alpha {
            order.push("Alpha");
        }
        if include_zeta {
            order.push("Zeta");
        }
        let mut reversed = order.clone();
        reversed.reverse();

        let first = build_registry(&order);
        let second = build_registry(&reversed);
        let first_names: Vec<&str> = first.names().collect();
        let second_names: Vec<&str> = second.names().collect();
        prop_assert_eq!(&first_names, &second_names);
        let mut sorted = first_names.clone();
        sorted.sort_unstable();
        prop_assert_eq!(&first_names, &sorted);
        let cloned = first.clone();
        prop_assert_eq!(cloned.names().collect::<Vec<_>>(), first_names);

        let library = load_validated_library();
        let source = "root = Stack([Text(@Upper(\"hi\"))])\n";
        let first_snapshot = parse_with_functions(source, &library, &first);
        let second_snapshot = parse_with_functions(source, &library, &second);
        prop_assert_eq!(&first_snapshot, &second_snapshot);
        prop_assert_eq!(text_of(&first_snapshot), Some("HI"));
    }
}

proptest! {
    #[test]
    fn deep_custom_function_returns_never_panic_or_overflow(depth in 0usize..=300) {
        let library = load_validated_library();
        let mut functions = CustomFunctions::new();
        functions.insert(
            "Upper",
            move |_args: &[Value]| -> Result<Value, CustomFunctionError> {
                let mut value = Value::String("hi".to_owned());
                for _ in 0..depth {
                    value = Value::Array(vec![value]);
                }
                Ok(value)
            },
        );
        let source = "$v = @Round(@Upper(\"hi\"))\nroot = Stack([Text(\"ok\")])\n";
        let first = parse_with_functions(source, &library, &functions);
        let second = parse_with_functions(source, &library, &functions);
        prop_assert_eq!(&first, &second);
        prop_assert!(first
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::PARSE_EXCEPTION));
        if depth > 0 {
            prop_assert!(first
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR));
        } else {
            prop_assert!(first.diagnostics().is_empty());
        }
    }
}
