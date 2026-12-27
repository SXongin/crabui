//! Deterministic property tests for public evaluation invariants.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::diagnostics::codes;
use crabui::{Limits, parse_with};
use proptest::prelude::*;

fn leaf_expression() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("null".to_owned()),
        Just("true".to_owned()),
        Just("false".to_owned()),
        (-1_000_000i64..1_000_000).prop_map(|value| value.to_string()),
        any::<f64>()
            .prop_filter("finite f64", |value| value.is_finite())
            .prop_map(|value| format!("{value:?}")),
        "[a-zA-Z0-9 ]{0,8}".prop_map(|text| format!("{text:?}")),
    ]
}

fn expression_strategy() -> impl Strategy<Value = String> {
    leaf_expression().prop_recursive(3, 48, 4, |inner| {
        prop_oneof![
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a} + {b})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a} * {b})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a} == {b})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a} >= {b})")),
            (inner.clone(), inner.clone(), inner.clone())
                .prop_map(|(a, b, c)| format!("({a} ? {b} : {c})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("[{a}, {b}]")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("{{k: {a}, n: {b}}}")),
            inner.clone().prop_map(|a| format!("@Count([{a}])")),
            inner.clone().prop_map(|a| format!("@Sort([{a}], \"\")")),
            (inner.clone(), inner.clone())
                .prop_map(|(a, b)| format!("@Filter([{a}, {b}], \"\", \">\", 0)")),
            inner
                .clone()
                .prop_map(|a| format!("@Each([{a}], \"v\", v)")),
            inner.prop_map(|a| format!("({a}).length")),
        ]
    })
}

proptest! {
    #[test]
    fn arbitrary_expressions_evaluate_deterministically_without_panics(
        expression in expression_strategy(),
        steps in 0usize..80,
    ) {
        let library = load_validated_library();
        let source = format!("root = Stack([Table([Col(\"v\", [{expression}])])])\n");
        let limits = Limits::default().with_max_eval_steps(steps);
        let first = parse_with(&source, &library, &limits);
        let second = parse_with(&source, &library, &limits);
        prop_assert_eq!(&first, &second);

        let exceeded = first
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED
                && diagnostic.message().starts_with("evaluation exceeds limit"));
        if exceeded {
            prop_assert!(first.evaluated_tree().root().is_none());
            prop_assert!(first.state_defaults().is_empty());
        }
    }

    #[test]
    fn mixed_numeric_and_nonnumeric_sort_is_total_and_deterministic(
        items in proptest::collection::vec(
            prop_oneof![
                Just("2".to_owned()),
                Just("10".to_owned()),
                Just("1x".to_owned()),
                Just("\"b\"".to_owned()),
                Just("\"10x\"".to_owned()),
                Just("null".to_owned()),
                Just("true".to_owned()),
            ],
            0..12,
        ),
        descending in any::<bool>(),
        steps in 0usize..80,
    ) {
        let library = load_validated_library();
        let direction = if descending { "\"desc\"" } else { "\"\"" };
        let source = format!(
            "root = Stack([Table([Col(\"v\", [@Sort([{}], {direction})])])])\n",
            items.join(", ")
        );
        let limits = Limits::default().with_max_eval_steps(steps);
        let first = parse_with(&source, &library, &limits);
        let second = parse_with(&source, &library, &limits);
        prop_assert_eq!(&first, &second);
        prop_assert!(
            first
                .diagnostics()
                .iter()
                .all(|diagnostic| diagnostic.code() != codes::PARSE_EXCEPTION)
        );
        if first
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        {
            prop_assert!(first.evaluated_tree().root().is_none());
        }
    }

    #[test]
    fn arbitrary_source_with_arbitrary_eval_step_limit_is_total(
        source in any::<String>(),
        steps in 0usize..120,
    ) {
        let library = load_validated_library();
        let limits = Limits::default().with_max_eval_steps(steps);
        let first = parse_with(&source, &library, &limits);
        let second = parse_with(&source, &library, &limits);
        prop_assert_eq!(&first, &second);
        for statement in first.statements() {
            let span = statement.span();
            prop_assert!(span.start() <= span.end());
            prop_assert!(span.end() <= source.len());
            prop_assert!(source.is_char_boundary(span.start()));
            prop_assert!(source.is_char_boundary(span.end()));
        }
    }
}
