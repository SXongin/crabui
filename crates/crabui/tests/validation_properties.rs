//! Deterministic property tests for validation-rule totality and limits.

use crabui::Limits;
use crabui::validation::{ValidationResult, ValidationRule, validate_value};
use crabui::value::{Object, Value};
use proptest::prelude::*;

fn leaf_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-1_000_000i64..1_000_000).prop_map(|value| Value::from_f64(value as f64)),
        any::<String>().prop_map(Value::String),
    ]
}

fn value_strategy() -> impl Strategy<Value = Value> {
    leaf_value().prop_recursive(3, 32, 4, |inner| {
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

fn rule_key() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("required"),
        Just("email"),
        Just("url"),
        Just("numeric"),
        Just("minLength"),
        Just("maxLength"),
        Just("min"),
        Just("max"),
        Just("pattern"),
        Just("unknown"),
    ]
}

fn rules_strategy() -> impl Strategy<Value = Value> {
    prop_oneof![
        value_strategy(),
        Just(Value::Object(Object::new())),
        prop::collection::vec((rule_key(), value_strategy()), 0..6).prop_map(|entries| {
            let mut object = Object::new();
            for (key, value) in entries {
                object.insert(key, value);
            }
            Value::Object(object)
        }),
    ]
}

fn is_empty_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(object) => object.is_empty(),
        _ => false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]
    #[test]
    fn arbitrary_values_and_rules_are_total_and_deterministic(
        value in value_strategy(),
        rules in rules_strategy(),
    ) {
        let limits = Limits::default();
        let first = validate_value(&value, &rules, &limits);
        let second = validate_value(&value, &rules, &limits);
        prop_assert_eq!(first, second);
        match first {
            ValidationResult::Pass => {
                prop_assert!(first.is_valid());
                prop_assert_eq!(first.failed_rule(), None);
            }
            ValidationResult::Fail(rule) => {
                prop_assert!(!first.is_valid());
                prop_assert_eq!(first.failed_rule(), Some(rule));
                prop_assert!(ValidationRule::ALL.contains(&rule));
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]
    #[test]
    fn pattern_rules_are_total_and_enforce_the_pattern_size_limit(
        pattern in ".{0,80}",
        value in value_strategy(),
        max_bytes in 0usize..80,
    ) {
        let mut object = Object::new();
        object.insert("pattern", Value::String(pattern.clone()));
        let rules = Value::Object(object);
        let limits = Limits::default().with_max_regex_pattern_bytes(max_bytes);
        let result = validate_value(&value, &rules, &limits);
        prop_assert_eq!(result, validate_value(&value, &rules, &limits));
        if is_empty_value(&value) {
            prop_assert_eq!(result, ValidationResult::Pass);
        } else {
            match result {
                ValidationResult::Pass => {}
                ValidationResult::Fail(rule) => {
                    prop_assert_eq!(rule, ValidationRule::Pattern);
                }
            }
            if max_bytes > 0 && pattern.len() > max_bytes {
                prop_assert_eq!(result, ValidationResult::Fail(ValidationRule::Pattern));
            }
        }
    }
}

fn empty_value_strategy() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        Just(Value::String(String::new())),
        Just(Value::Array(Vec::new())),
        Just(Value::Object(Object::new())),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn empty_values_skip_non_required_rules_but_fail_required(
        value in empty_value_strategy(),
        rules in rules_strategy(),
    ) {
        let required = matches!(
            &rules,
            Value::Object(object) if matches!(object.get("required"), Some(Value::Bool(true)))
        );
        let result = validate_value(&value, &rules, &Limits::default());
        if required {
            prop_assert_eq!(result, ValidationResult::Fail(ValidationRule::Required));
        } else {
            prop_assert_eq!(result, ValidationResult::Pass);
        }
    }
}
