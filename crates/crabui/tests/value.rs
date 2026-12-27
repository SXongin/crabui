//! Public-API tests for the finite `crabui::value` model.

use std::cmp::Ordering;

use crabui::value::{JsonError, Number, Object, Value};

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

    let too_deep = JsonError::NestingTooDeep;
    assert_eq!(
        too_deep.to_string(),
        "value nesting exceeds the maximum conversion depth"
    );
}

fn number(value: f64) -> Number {
    Number::new(value).expect("finite test number")
}

#[test]
fn object_preserves_insertion_order_and_map_operations() {
    let mut object = Object::new();
    assert!(object.is_empty());
    assert_eq!(object.len(), 0);
    assert_eq!(object.get("missing"), None);

    assert_eq!(object.insert("b", Value::Bool(true)), None);
    assert_eq!(object.insert("a", Value::Number(number(1.0))), None);
    assert_eq!(object.insert("c", Value::Null), None);
    assert!(!object.is_empty());
    assert_eq!(object.len(), 3);

    // Overwriting keeps the original insertion position and returns the old value.
    assert_eq!(
        object.insert("b", Value::Bool(false)),
        Some(Value::Bool(true))
    );
    assert_eq!(
        object
            .iter()
            .map(|(key, value)| (key, value.clone()))
            .collect::<Vec<_>>(),
        vec![
            ("b", Value::Bool(false)),
            ("a", Value::Number(number(1.0))),
            ("c", Value::Null),
        ]
    );
    assert_eq!(object.keys().collect::<Vec<_>>(), vec!["b", "a", "c"]);
    assert_eq!(
        object.values().cloned().collect::<Vec<_>>(),
        vec![Value::Bool(false), Value::Number(number(1.0)), Value::Null,]
    );
    assert!(object.contains_key("a"));
    assert!(!object.contains_key("missing"));

    *object.get_mut("a").expect("present key") = Value::String("updated".to_owned());
    assert_eq!(object.get("a"), Some(&Value::String("updated".to_owned())));

    // Removing keeps the order of the remaining entries.
    assert_eq!(object.remove("b"), Some(Value::Bool(false)));
    assert_eq!(object.remove("b"), None);
    assert_eq!(object.keys().collect::<Vec<_>>(), vec!["a", "c"]);

    let mut with_capacity = Object::with_capacity(4);
    with_capacity.insert("only", Value::Null);
    assert_eq!(with_capacity.len(), 1);
    with_capacity.clear();
    assert!(with_capacity.is_empty());
}

#[test]
fn object_iterates_by_value_and_reference_and_extends_in_order() {
    let object: Object = [
        ("second", Value::Number(number(2.0))),
        ("first", Value::Number(number(1.0))),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value))
    .collect();
    assert_eq!(object.keys().collect::<Vec<_>>(), vec!["second", "first"]);

    let mut iterated = Vec::new();
    for (key, value) in &object {
        iterated.push((key.to_owned(), value.clone()));
    }
    assert_eq!(iterated.len(), 2);
    assert_eq!(iterated[0].0, "second");
    assert_eq!(iterated[1].0, "first");

    let mut mutable = object.clone();
    for (key, value) in &mut mutable {
        if key == "first" {
            *value = Value::Null;
        }
    }
    assert_eq!(mutable.get("first"), Some(&Value::Null));

    let mut extended = Object::default();
    extended.extend([
        ("b".to_owned(), Value::Number(number(1.0))),
        ("a".to_owned(), Value::Number(number(2.0))),
        ("b".to_owned(), Value::Number(number(3.0))),
    ]);
    assert_eq!(extended.keys().collect::<Vec<_>>(), vec!["b", "a"]);
    assert_eq!(extended.get("b"), Some(&Value::Number(number(3.0))));

    let owned = object.clone().into_iter().collect::<Vec<_>>();
    assert_eq!(owned[0].0, "second");
    assert_eq!(owned[1].0, "first");
}

#[test]
fn object_equality_is_order_sensitive() {
    let build = |entries: &[(&str, Value)]| {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect::<Object>()
    };

    let first = build(&[("a", Value::Number(number(1.0))), ("b", Value::Null)]);
    let same_order = build(&[("a", Value::Number(number(1.0))), ("b", Value::Null)]);
    let reversed = build(&[("b", Value::Null), ("a", Value::Number(number(1.0)))]);
    let different_value = build(&[("a", Value::Number(number(2.0))), ("b", Value::Null)]);

    assert_eq!(first, same_order);
    assert_ne!(first, reversed);
    assert_ne!(first, different_value);
    assert_ne!(first, Object::new());
    assert_eq!(Object::default(), Object::new());
}

#[test]
fn object_serializes_and_deserializes_in_insertion_order() {
    let mut object = Object::new();
    object.insert("b", Value::Number(number(2.0)));
    object.insert("a", Value::String("one".to_owned()));
    object.insert("nested", Value::Object(Object::new()));

    assert_eq!(
        serde_json::to_string(&object).expect("serialize object"),
        r#"{"b":2,"a":"one","nested":{}}"#
    );

    let parsed: Object =
        serde_json::from_str(r#"{"z":true,"a":null,"m":[1,2]}"#).expect("deserialize object");
    assert_eq!(parsed.keys().collect::<Vec<_>>(), vec!["z", "a", "m"]);
    assert_eq!(parsed.get("z"), Some(&Value::Bool(true)));
    assert_eq!(parsed.get("a"), Some(&Value::Null));
    assert_eq!(
        parsed.get("m"),
        Some(&Value::Array(vec![
            Value::Number(number(1.0)),
            Value::Number(number(2.0)),
        ]))
    );
    assert!(format!("{object:?}").contains("Object"));
}

#[test]
fn object_serde_json_conversions_preserve_order_and_check_numbers() {
    let mut object = Object::new();
    object.insert("second", Value::Number(number(2.0)));
    object.insert("first", Value::Number(number(1.0)));

    let map = object.to_json();
    assert_eq!(map.keys().collect::<Vec<_>>(), vec!["second", "first"]);
    assert_eq!(
        serde_json::to_string(&map).expect("serialize map"),
        r#"{"second":2,"first":1}"#
    );

    let converted: Object = map.clone().try_into().expect("convert map");
    assert_eq!(converted, object);

    let from_inherent = Object::from_json(map).expect("convert map");
    assert_eq!(from_inherent, object);

    let from_map: serde_json::Map<String, serde_json::Value> = object.clone().into();
    assert_eq!(from_map.keys().collect::<Vec<_>>(), vec!["second", "first"]);

    let mut bad_map = serde_json::Map::new();
    bad_map.insert(
        "huge".to_owned(),
        serde_json::Value::Number(serde_json::Number::from(u64::MAX)),
    );
    assert_eq!(
        Object::try_from(bad_map),
        Err(JsonError::UnrepresentableNumber)
    );

    let borrowed = serde_json::json!({"b": 1, "a": 2});
    let borrowed_map = borrowed.as_object().expect("json object");
    let from_borrowed = Object::try_from(borrowed_map).expect("convert borrowed map");
    assert_eq!(from_borrowed.keys().collect::<Vec<_>>(), vec!["b", "a"]);
}

#[test]
fn value_from_f64_collapses_non_finite_inputs_to_null() {
    assert_eq!(
        Value::from_f64(2.5),
        Value::Number(Number::new(2.5).expect("finite"))
    );
    assert_eq!(Value::from_f64(f64::NAN), Value::Null);
    assert_eq!(Value::from_f64(f64::INFINITY), Value::Null);
    assert_eq!(Value::from_f64(f64::NEG_INFINITY), Value::Null);
    assert_eq!(
        Value::from_f64(-0.0),
        Value::Number(Number::new(0.0).expect("finite"))
    );
}

#[test]
fn value_json_conversion_covers_every_variant_in_order() {
    let mut nested = Object::new();
    nested.insert("z", Value::Bool(true));
    nested.insert(
        "a",
        Value::Array(vec![Value::Null, Value::String("text".to_owned())]),
    );

    let value = Value::Array(vec![
        Value::Null,
        Value::Bool(false),
        Value::Number(number(3.0)),
        Value::String("hello".to_owned()),
        Value::Object(nested),
    ]);

    let json = value.to_json();
    assert_eq!(
        serde_json::to_string(&json).expect("serialize json"),
        r#"[null,false,3,"hello",{"z":true,"a":[null,"text"]}]"#
    );
    assert_eq!(Value::from_json(json.clone()).expect("from json"), value);
    assert_eq!(Value::try_from(&json).expect("try from json ref"), value);
    let back: serde_json::Value = value.clone().into();
    assert_eq!(back, json);
    let borrowed: serde_json::Value = (&value).into();
    assert_eq!(borrowed, json);

    // Conversion from a borrowed JSON value keeps object key order.
    let ordered =
        serde_json::from_str::<serde_json::Value>(r#"{"second":1,"first":2}"#).expect("json");
    let converted = Value::try_from(&ordered).expect("convert ordered json");
    let Value::Object(object) = &converted else {
        panic!("expected object");
    };
    assert_eq!(object.keys().collect::<Vec<_>>(), vec!["second", "first"]);
    assert_eq!(
        serde_json::to_string(&converted).expect("serialize converted"),
        r#"{"second":1,"first":2}"#
    );
}

#[test]
fn value_json_conversion_propagates_checked_number_errors() {
    let unrepresentable = serde_json::json!({"huge": u64::MAX});
    assert_eq!(
        Value::from_json(unrepresentable.clone()),
        Err(JsonError::UnrepresentableNumber)
    );
    assert_eq!(
        Value::try_from(&unrepresentable),
        Err(JsonError::UnrepresentableNumber)
    );

    let nested = serde_json::json!([1, {"big": 9007199254740993_u64}]);
    assert_eq!(
        Value::from_json(nested),
        Err(JsonError::UnrepresentableNumber)
    );
}

#[test]
fn value_serialization_is_deterministic_and_deserializes_ordered() {
    let mut object = Object::new();
    object.insert("b", Value::Number(number(2.0)));
    object.insert("a", Value::String("one".to_owned()));
    let value = Value::Object(object);

    let first = serde_json::to_string(&value).expect("serialize value");
    let second = serde_json::to_string(&value).expect("serialize value again");
    assert_eq!(first, second);
    assert_eq!(first, r#"{"b":2,"a":"one"}"#);

    let parsed: Value =
        serde_json::from_str(r#"{"b":2,"a":"one","c":[true,null]}"#).expect("deserialize value");
    let Value::Object(parsed_object) = parsed else {
        panic!("expected object");
    };
    assert_eq!(
        parsed_object.keys().collect::<Vec<_>>(),
        vec!["b", "a", "c"]
    );
    assert_eq!(parsed_object.get("b"), Some(&Value::Number(number(2.0))));

    assert!(serde_json::from_str::<Value>(r#"{"huge":18446744073709551615}"#).is_err());
}

fn nested_json_arrays(depth: usize, leaf: serde_json::Value) -> serde_json::Value {
    let mut value = leaf;
    for _ in 0..depth {
        value = serde_json::Value::Array(vec![value]);
    }
    value
}

#[test]
fn deeply_nested_json_values_are_rejected_without_stack_overflow() {
    let max = crabui::value::MAX_JSON_NESTING_DEPTH;
    let allowed = nested_json_arrays(max, serde_json::Value::Null);
    assert!(Value::from_json(allowed.clone()).is_ok());
    assert!(Value::try_from(&allowed).is_ok());

    let too_deep = nested_json_arrays(max + 1, serde_json::Value::Null);
    assert_eq!(
        Value::from_json(too_deep.clone()),
        Err(JsonError::NestingTooDeep)
    );
    assert_eq!(Value::try_from(&too_deep), Err(JsonError::NestingTooDeep));

    let mut map = serde_json::Map::new();
    map.insert("value".to_owned(), too_deep.clone());
    assert_eq!(
        Object::from_json(map.clone()),
        Err(JsonError::NestingTooDeep)
    );
    assert_eq!(Object::try_from(&map), Err(JsonError::NestingTooDeep));

    let very_deep = nested_json_arrays(4096, serde_json::Value::Null);
    assert_eq!(Value::from_json(very_deep), Err(JsonError::NestingTooDeep));
    let very_deep = nested_json_arrays(4096, serde_json::Value::Null);
    assert_eq!(Value::try_from(&very_deep), Err(JsonError::NestingTooDeep));
}

#[test]
fn deeply_nested_values_convert_to_json_without_stack_overflow() {
    let depth = 4096;
    let mut value = Value::Null;
    for _ in 0..depth {
        value = Value::Array(vec![value]);
    }
    let json = value.to_json();
    let mut cursor = &json;
    for _ in 0..depth {
        let serde_json::Value::Array(items) = cursor else {
            panic!("expected nested array");
        };
        assert_eq!(items.len(), 1);
        cursor = &items[0];
    }
    assert_eq!(cursor, &serde_json::Value::Null);

    let mut object = Object::new();
    object.insert("deep", value);
    let map = object.to_json();
    assert!(matches!(map.get("deep"), Some(serde_json::Value::Array(_))));
}

fn nested_values(depth: usize) -> Value {
    let mut value = Value::Null;
    for _ in 0..depth {
        value = Value::Array(vec![value]);
    }
    value
}

fn drop_value_iteratively(value: Value) {
    let mut stack = vec![value];
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(items) => stack.extend(items),
            Value::Object(object) => {
                for (_, child) in object {
                    stack.push(child);
                }
            }
            _ => {}
        }
    }
}

#[test]
fn value_serialization_is_depth_bounded() {
    let max = crabui::value::MAX_JSON_NESTING_DEPTH;
    let allowed = nested_values(max);
    let serialized = serde_json::to_string(&allowed).expect("max depth serializes");
    assert!(serialized.starts_with("[["));
    assert!(serde_json::to_value(&allowed).is_ok());
    assert_eq!(
        Value::from_json(allowed.to_json()).expect("canonical JSON converts back"),
        allowed
    );
    drop_value_iteratively(allowed);

    let too_deep = nested_values(max + 1);
    let error = serde_json::to_string(&too_deep).expect_err("max+1 must fail");
    assert!(
        error
            .to_string()
            .contains(&JsonError::NestingTooDeep.to_string()),
        "unexpected serializer error: {error}"
    );
    assert!(serde_json::to_value(&too_deep).is_err());
    let mut output = Vec::new();
    let mut serializer = serde_json::Serializer::new(&mut output);
    assert!(serde::Serialize::serialize(&too_deep, &mut serializer).is_err());
    drop_value_iteratively(too_deep);

    let very_deep = nested_values(10_000);
    assert!(serde_json::to_string(&very_deep).is_err());
    assert!(serde_json::to_value(&very_deep).is_err());
    drop_value_iteratively(very_deep);
}

#[test]
fn object_serialization_is_depth_bounded() {
    let max = crabui::value::MAX_JSON_NESTING_DEPTH;
    let mut allowed = Object::new();
    allowed.insert("value", nested_values(max - 1));
    assert!(serde_json::to_string(&allowed).is_ok());
    assert!(serde_json::to_value(&allowed).is_ok());
    for (_, child) in allowed {
        drop_value_iteratively(child);
    }

    let mut too_deep = Object::new();
    too_deep.insert("value", nested_values(max));
    let error = serde_json::to_string(&too_deep).expect_err("object + max arrays must fail");
    assert!(
        error
            .to_string()
            .contains(&JsonError::NestingTooDeep.to_string()),
        "unexpected serializer error: {error}"
    );
    assert!(serde_json::to_value(&too_deep).is_err());
    let mut output = Vec::new();
    let mut serializer = serde_json::Serializer::new(&mut output);
    assert!(serde::Serialize::serialize(&too_deep, &mut serializer).is_err());
    for (_, child) in too_deep {
        drop_value_iteratively(child);
    }

    let mut very_deep = Object::new();
    very_deep.insert("deep", nested_values(10_000));
    assert!(serde_json::to_string(&very_deep).is_err());
    assert!(serde_json::to_value(&very_deep).is_err());
    for (_, child) in very_deep {
        drop_value_iteratively(child);
    }
}
