//! Public-API tests for OpenUI 1.0 validation rules (`language.md` §5.4).

use crabui::Limits;
use crabui::validation::{ValidationResult, ValidationRule, validate_value};
use crabui::value::{Number, Object, Value};

fn number(value: f64) -> Value {
    Value::Number(Number::new(value).expect("finite test number"))
}

fn rules(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let mut object = Object::new();
    for (key, value) in entries {
        object.insert(key, value);
    }
    Value::Object(object)
}

fn check(value: Value, rules: Value) -> ValidationResult {
    validate_value(&value, &rules, &Limits::default())
}

#[test]
fn required_rejects_empty_values_and_accepts_non_empty_values() {
    let required = rules([("required", Value::Bool(true))]);
    for empty in [
        Value::Null,
        Value::String(String::new()),
        Value::Array(Vec::new()),
        Value::Object(Object::new()),
    ] {
        assert_eq!(
            check(empty, required.clone()),
            ValidationResult::Fail(ValidationRule::Required)
        );
    }
    for non_empty in [
        Value::Bool(false),
        Value::Bool(true),
        number(0.0),
        Value::String(" ".to_owned()),
        Value::Array(vec![Value::Null]),
        rules([("key", Value::Null)]),
    ] {
        assert_eq!(check(non_empty, required.clone()), ValidationResult::Pass);
    }
    assert_eq!(
        ValidationResult::Pass.failed_rule(),
        None,
        "passing results carry no failing rule"
    );
    assert_eq!(
        ValidationResult::Fail(ValidationRule::Required).failed_rule(),
        Some(ValidationRule::Required)
    );
    assert_eq!(ValidationRule::Required.name(), "required");
    assert!(ValidationResult::Pass.is_valid());
    assert!(!ValidationResult::Fail(ValidationRule::Required).is_valid());
}

#[test]
fn canonical_rules_are_exposed_in_spec_order() {
    assert_eq!(
        ValidationRule::ALL.map(ValidationRule::name),
        [
            "required",
            "email",
            "url",
            "numeric",
            "minLength",
            "maxLength",
            "min",
            "max",
            "pattern",
        ]
    );
}
