//! Public-API tests for the finite `crabui::value` model.

use std::cmp::Ordering;

use crabui::value::{JsonError, Number};

#[test]
fn number_rejects_non_finite_values() {
    assert!(Number::new(f64::NAN).is_none());
    assert!(Number::new(f64::INFINITY).is_none());
    assert!(Number::new(f64::NEG_INFINITY).is_none());
    assert!(Number::try_from(f64::NAN).is_err());
    assert!(Number::try_from(f64::INFINITY).is_err());
    assert!(Number::try_from(f64::NEG_INFINITY).is_err());

    let finite = Number::new(1.5).expect("finite number");
    assert_eq!(finite.as_f64(), 1.5);
    assert_eq!(f64::from(finite), 1.5);

    let zero = Number::new(-0.0).expect("negative zero is finite");
    assert_eq!(zero.as_f64(), 0.0);
    assert_eq!(zero, Number::new(0.0).expect("positive zero"));
    assert_eq!(
        zero.cmp(&Number::new(0.0).expect("positive zero")),
        Ordering::Equal
    );
}

#[test]
fn number_has_stable_equality_and_numeric_ordering() {
    let one = Number::new(1.0).expect("one");
    let two = Number::new(2.0).expect("two");
    let negative = Number::new(-3.5).expect("negative");

    assert!(negative < one);
    assert!(one < two);
    assert_eq!(one.cmp(&two), Ordering::Less);
    assert_eq!(two.cmp(&one), Ordering::Greater);
    assert_eq!(one.cmp(&one.clone()), Ordering::Equal);

    let mut numbers = [two, negative, one];
    numbers.sort();
    assert_eq!(numbers, [negative, one, two]);
}

#[test]
fn number_has_clone_copy_debug_and_deterministic_json() {
    let number = Number::new(1.5).expect("number");
    let copied = number;
    assert_eq!(copied, number);
    assert_eq!(format!("{number:?}"), "Number(1.5)");

    assert_eq!(
        serde_json::to_string(&Number::new(2.0).expect("two")).expect("serialize integral"),
        "2"
    );
    assert_eq!(
        serde_json::to_string(&Number::new(2.5).expect("fraction")).expect("serialize fraction"),
        "2.5"
    );

    let parsed: Number = serde_json::from_str("2.5").expect("deserialize number");
    assert_eq!(parsed, Number::new(2.5).expect("2.5"));
    assert!(serde_json::from_str::<Number>("1e999").is_err());
}

#[test]
fn number_serde_json_conversions_are_checked() {
    let number = Number::from_json(serde_json::from_str("2.5").expect("json number")).expect("2.5");
    assert_eq!(number, Number::new(2.5).expect("2.5"));
    let number = Number::from_json(serde_json::from_str("2").expect("json number")).expect("2");
    assert_eq!(number, Number::new(2.0).expect("2"));

    let integer: serde_json::Number = serde_json::from_str("3").expect("json number");
    let converted = Number::try_from(integer).expect("integer is representable");
    assert_eq!(converted, Number::new(3.0).expect("3"));

    assert_eq!(
        Number::new(2.0).expect("two").to_json(),
        serde_json::from_str::<serde_json::Number>("2").expect("json two")
    );
    assert_eq!(
        Number::new(-0.5).expect("fraction").to_json().to_string(),
        "-0.5"
    );

    // Integers outside the exact finite-f64 range are rejected.
    let too_large = serde_json::Number::from(u64::MAX);
    assert_eq!(
        Number::try_from(too_large.clone()),
        Err(JsonError::UnrepresentableNumber)
    );
    let too_small = serde_json::Number::from(i64::MIN + 1);
    assert_eq!(
        Number::try_from(too_small),
        Err(JsonError::UnrepresentableNumber)
    );
}

#[test]
fn json_error_is_a_standard_error_with_deterministic_message() {
    let error = JsonError::UnrepresentableNumber;
    assert_eq!(format!("{error:?}"), "UnrepresentableNumber");
    assert_eq!(
        error.to_string(),
        "number cannot be represented exactly as a finite f64"
    );
    let _: &dyn std::error::Error = &error;

    let non_finite = JsonError::NonFiniteNumber;
    assert_eq!(
        non_finite.to_string(),
        "number is not finite and cannot be represented"
    );
}
