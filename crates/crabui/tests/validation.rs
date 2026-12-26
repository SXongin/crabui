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
fn email_checks_shape_and_skips_empty_values() {
    let email = rules([("email", Value::Bool(true))]);
    for valid in ["a@b.co", "first.last+tag@example.travel"] {
        assert_eq!(
            check(Value::String(valid.to_owned()), email.clone()),
            ValidationResult::Pass,
            "{valid:?}"
        );
    }
    for invalid in ["a b@c.d", "a@b", "a@b.", "@b.co", "a@@b.co", "a@b@c.d"] {
        assert_eq!(
            check(Value::String(invalid.to_owned()), email.clone()),
            ValidationResult::Fail(ValidationRule::Email),
            "{invalid:?}"
        );
    }
    assert_eq!(
        check(Value::String(String::new()), email.clone()),
        ValidationResult::Pass,
        "empty values skip non-required rules"
    );
    assert_eq!(
        check(number(3.0), email),
        ValidationResult::Fail(ValidationRule::Email)
    );
}

#[test]
fn url_requires_an_absolute_scheme_and_host() {
    let url = rules([("url", Value::Bool(true))]);
    for valid in [
        "https://openui.com/x",
        "http://localhost:8080/path?query=1#fragment",
        "ftp://files.example.com/archive",
        "custom+scheme://host",
    ] {
        assert_eq!(
            check(Value::String(valid.to_owned()), url.clone()),
            ValidationResult::Pass,
            "{valid:?}"
        );
    }
    for invalid in [
        "openui.com",
        "https://",
        "https:///path",
        "https://exa mple.com",
        "mailto:a@b.co",
        "1http://host",
        "https://:8080/path",
    ] {
        assert_eq!(
            check(Value::String(invalid.to_owned()), url.clone()),
            ValidationResult::Fail(ValidationRule::Url),
            "{invalid:?}"
        );
    }
    assert_eq!(
        check(Value::String(String::new()), url.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(number(3.0), url),
        ValidationResult::Fail(ValidationRule::Url)
    );
}

#[test]
fn numeric_accepts_numbers_and_ecmascript_parse_float_strings() {
    let numeric = rules([("numeric", Value::Bool(true))]);
    for valid in [
        number(3.0),
        number(-0.5),
        Value::String("12abc".to_owned()),
        Value::String("  -12.5e+3 trailing".to_owned()),
        Value::String(".5".to_owned()),
        Value::String("0x10".to_owned()),
        Value::String("Infinity".to_owned()),
    ] {
        assert_eq!(
            check(valid.clone(), numeric.clone()),
            ValidationResult::Pass,
            "{valid:?}"
        );
    }
    for invalid in [
        Value::String("abc".to_owned()),
        Value::String("   ".to_owned()),
        Value::String("+".to_owned()),
        Value::String(".".to_owned()),
        Value::String("NaN".to_owned()),
        Value::Bool(true),
        Value::Array(vec![number(1.0)]),
    ] {
        assert_eq!(
            check(invalid.clone(), numeric.clone()),
            ValidationResult::Fail(ValidationRule::Numeric),
            "{invalid:?}"
        );
    }
    assert_eq!(
        check(Value::String(String::new()), numeric),
        ValidationResult::Pass
    );
}

#[test]
fn length_rules_check_strings_and_arrays_and_skip_empty_values() {
    let min_length = rules([("minLength", number(3.0))]);
    assert_eq!(
        check(Value::String("ab".to_owned()), min_length.clone()),
        ValidationResult::Fail(ValidationRule::MinLength)
    );
    assert_eq!(
        check(Value::String("abc".to_owned()), min_length.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(
            Value::Array(vec![Value::Null, Value::Null]),
            min_length.clone()
        ),
        ValidationResult::Fail(ValidationRule::MinLength)
    );
    assert_eq!(
        check(
            Value::Array(vec![Value::Null, Value::Null, Value::Null]),
            min_length.clone()
        ),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::Array(Vec::new()), min_length.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(number(12.0), min_length),
        ValidationResult::Fail(ValidationRule::MinLength)
    );

    let max_length = rules([("maxLength", number(3.0))]);
    assert_eq!(
        check(Value::String("abcd".to_owned()), max_length.clone()),
        ValidationResult::Fail(ValidationRule::MaxLength)
    );
    assert_eq!(
        check(Value::String("abc".to_owned()), max_length.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(
            Value::Array(vec![Value::Null, Value::Null, Value::Null, Value::Null]),
            max_length.clone()
        ),
        ValidationResult::Fail(ValidationRule::MaxLength)
    );
    assert_eq!(
        check(Value::String(String::new()), max_length),
        ValidationResult::Pass
    );
}

#[test]
fn min_and_max_are_inclusive_numeric_bounds() {
    let min = rules([("min", number(5.0))]);
    assert_eq!(
        check(number(4.0), min.clone()),
        ValidationResult::Fail(ValidationRule::Min)
    );
    assert_eq!(check(number(5.0), min.clone()), ValidationResult::Pass);
    assert_eq!(check(number(6.0), min.clone()), ValidationResult::Pass);
    assert_eq!(
        check(Value::String("6".to_owned()), min.clone()),
        ValidationResult::Fail(ValidationRule::Min)
    );
    assert_eq!(
        check(number(1.0), rules([("min", number(-1.5))])),
        ValidationResult::Pass
    );

    let max = rules([("max", number(5.0))]);
    assert_eq!(check(number(5.0), max.clone()), ValidationResult::Pass);
    assert_eq!(check(number(4.0), max.clone()), ValidationResult::Pass);
    assert_eq!(
        check(number(6.0), max.clone()),
        ValidationResult::Fail(ValidationRule::Max)
    );
    assert_eq!(
        check(Value::String("4".to_owned()), max.clone()),
        ValidationResult::Fail(ValidationRule::Max)
    );
    assert_eq!(
        check(Value::String(String::new()), max),
        ValidationResult::Pass
    );
}

#[test]
fn malformed_rules_and_unknown_keys_are_ignored_safely() {
    let value = Value::String("ab".to_owned());
    assert_eq!(check(value.clone(), Value::Null), ValidationResult::Pass);
    assert_eq!(
        check(value.clone(), Value::String("required".to_owned())),
        ValidationResult::Pass
    );
    assert_eq!(
        check(
            value.clone(),
            rules([
                ("unknownRule", Value::Bool(true)),
                ("required", Value::Bool(false)),
                ("email", Value::String("true".to_owned())),
                ("url", number(1.0)),
                ("numeric", Value::Bool(false)),
                ("minLength", Value::String("3".to_owned())),
                ("maxLength", number(-1.0)),
                ("min", Value::Bool(true)),
                ("max", Value::Null),
            ])
        ),
        ValidationResult::Pass
    );
    assert_eq!(
        check(
            value,
            rules([
                ("minLength", number(1.0)),
                ("maxLength", number(3.0)),
                ("email", Value::Bool(false)),
            ])
        ),
        ValidationResult::Pass
    );
}

#[test]
fn first_failing_rule_follows_canonical_order_not_object_order() {
    assert_eq!(
        check(
            Value::String("ab".to_owned()),
            rules([
                ("pattern", Value::String("^x$".to_owned())),
                ("maxLength", number(1.0)),
                ("minLength", number(3.0)),
                ("numeric", Value::Bool(true)),
                ("url", Value::Bool(true)),
                ("email", Value::Bool(true)),
            ])
        ),
        ValidationResult::Fail(ValidationRule::Email)
    );
    assert_eq!(
        check(
            Value::String("ab".to_owned()),
            rules([
                ("maxLength", number(1.0)),
                ("minLength", number(3.0)),
                ("email", Value::Bool(false)),
            ])
        ),
        ValidationResult::Fail(ValidationRule::MinLength)
    );
    assert_eq!(
        check(
            Value::String("ab".to_owned()),
            rules([
                ("email", Value::Bool(true)),
                ("required", Value::Bool(true)),
            ])
        ),
        ValidationResult::Fail(ValidationRule::Email),
        "required passes before the later email failure"
    );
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
