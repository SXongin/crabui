//! Property tests for the finite value model and JSON conversions.

use crabui::value::{JsonError, MAX_JSON_NESTING_DEPTH, Number, Object, Value};
use proptest::prelude::*;
use serde_json::Value as JsonValue;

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
    leaf.prop_recursive(4, 64, 8, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..8).prop_map(Value::Array),
            prop::collection::vec((any::<String>(), inner), 0..8)
                .prop_map(|entries| { Value::Object(entries.into_iter().collect()) }),
        ]
    })
}

fn json_number_strategy() -> impl Strategy<Value = serde_json::Number> {
    prop_oneof![
        any::<i64>().prop_map(serde_json::Number::from),
        any::<u64>().prop_map(serde_json::Number::from),
        finite_f64().prop_map(|value| serde_json::Number::from_f64(value).expect("finite")),
        Just(serde_json::Number::from(u64::MAX)),
        Just(serde_json::Number::from(i64::MIN)),
    ]
}

fn json_value_strategy() -> impl Strategy<Value = JsonValue> {
    let leaf = prop_oneof![
        Just(JsonValue::Null),
        any::<bool>().prop_map(JsonValue::Bool),
        json_number_strategy().prop_map(JsonValue::Number),
        any::<String>().prop_map(JsonValue::String),
    ];
    leaf.prop_recursive(4, 64, 8, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..8).prop_map(JsonValue::Array),
            prop::collection::vec((any::<String>(), inner), 0..8).prop_map(|entries| {
                let mut map = serde_json::Map::new();
                for (key, value) in entries {
                    map.insert(key, value);
                }
                JsonValue::Object(map)
            }),
        ]
    })
}

proptest! {
    #[test]
    fn number_construction_enforces_finiteness(raw in any::<f64>()) {
        match Number::new(raw) {
            Some(number) => {
                prop_assert!(number.as_f64().is_finite());
                prop_assert_eq!(number.as_f64().to_bits(), raw.to_bits());
                prop_assert_eq!(Value::from_f64(raw), Value::Number(number));
            }
            None => {
                prop_assert!(!raw.is_finite());
                prop_assert!(Number::try_from(raw).is_err());
                prop_assert_eq!(Value::from_f64(raw), Value::Null);
            }
        }
    }

    #[test]
    fn number_ordering_matches_numeric_comparison(
        left in finite_f64(),
        right in finite_f64(),
    ) {
        let left_number = Number::new(left).expect("finite");
        let right_number = Number::new(right).expect("finite");
        prop_assert_eq!(
            left_number.cmp(&right_number),
            left.partial_cmp(&right).expect("finite values compare")
        );
        prop_assert_eq!(left_number == right_number, left == right);
    }

    #[test]
    fn value_json_round_trip_is_lossless(value in value_strategy()) {
        let json = value.to_json();
        let from_json = Value::from_json(json.clone()).expect("canonical JSON converts back");
        prop_assert_eq!(&from_json, &value);
        prop_assert_eq!(
            Value::try_from(&json).expect("borrowed conversion"),
            value.clone()
        );

        let text = serde_json::to_string(&value).expect("serialize value");
        let reparsed: Value = serde_json::from_str(&text).expect("deserialize value");
        prop_assert_eq!(&reparsed, &value);
        prop_assert_eq!(
            text,
            serde_json::to_string(&reparsed).expect("serialize reparsed value")
        );
    }

    #[test]
    fn object_equality_tracks_insertion_order(
        keys in prop::sample::subsequence(vec!["a", "b", "c", "d"], 2..=4),
        values in prop::collection::vec(any::<bool>(), 0..8),
    ) {
        let entries: Vec<(String, Value)> = keys
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let value = values.get(index).copied().unwrap_or(false);
                ((*key).to_owned(), Value::Bool(value))
            })
            .collect();
        let first: Object = entries.iter().cloned().collect();
        let same: Object = entries.iter().cloned().collect();
        let reversed_entries: Vec<(String, Value)> = entries.iter().rev().cloned().collect();
        let reversed: Object = reversed_entries.into_iter().collect();

        prop_assert_eq!(&first, &same);
        prop_assert_ne!(&first, &reversed);
        prop_assert_eq!(first.keys().collect::<Vec<_>>(), keys.to_vec());

        let text = serde_json::to_string(&first).expect("serialize object");
        let reparsed: Object = serde_json::from_str(&text).expect("deserialize object");
        prop_assert_eq!(&reparsed, &first);
        prop_assert_eq!(
            text,
            serde_json::to_string(&reparsed).expect("serialize reparsed object")
        );
    }

    #[test]
    fn arbitrary_json_values_convert_without_panics(json in json_value_strategy()) {
        let owned = Value::try_from(json.clone());
        let borrowed = Value::try_from(&json);
        prop_assert_eq!(owned.is_ok(), borrowed.is_ok());

        if let Ok(value) = owned {
            prop_assert_eq!(borrowed.expect("both conversions agree"), value.clone());
            let back = value.to_json();
            let again = Value::from_json(back).expect("canonical JSON converts back");
            prop_assert_eq!(&again, &value);
            prop_assert_eq!(
                serde_json::to_string(&value).expect("serialize value"),
                serde_json::to_string(&again).expect("serialize again")
            );
            prop_assert_eq!(
                serde_json::to_string(&value).expect("serialize value"),
                serde_json::to_string(&value).expect("repeat serialization")
            );
        }
    }
}

fn nested_json_arrays(depth: usize, leaf: JsonValue) -> JsonValue {
    let mut value = leaf;
    for _ in 0..depth {
        value = JsonValue::Array(vec![value]);
    }
    value
}

proptest! {
    #[test]
    fn json_nesting_depth_contract_has_checked_boundary(
        depth in 0usize..=(MAX_JSON_NESTING_DEPTH + 16),
    ) {
        let json = nested_json_arrays(depth, JsonValue::String("leaf".to_owned()));
        let owned = Value::from_json(json.clone());
        let borrowed = Value::try_from(&json);
        prop_assert_eq!(owned.is_ok(), borrowed.is_ok());
        if depth <= MAX_JSON_NESTING_DEPTH {
            let value = owned.expect("shallow enough");
            let borrowed = borrowed.expect("shallow enough");
            prop_assert_eq!(&value, &borrowed);
            let round_trip = Value::from_json(value.to_json())
                .expect("canonical JSON converts back");
            prop_assert_eq!(&round_trip, &value);
        } else {
            prop_assert_eq!(owned, Err(JsonError::NestingTooDeep));
            prop_assert_eq!(borrowed, Err(JsonError::NestingTooDeep));
        }
    }

    #[test]
    fn deeply_nested_json_values_convert_without_stack_overflow(
        depth in (MAX_JSON_NESTING_DEPTH + 1)..=256usize,
        as_object_root in any::<bool>(),
    ) {
        let inner = nested_json_arrays(depth, JsonValue::Bool(true));
        let json = if as_object_root {
            let mut map = serde_json::Map::new();
            map.insert("deep".to_owned(), inner);
            JsonValue::Object(map)
        } else {
            inner
        };
        prop_assert_eq!(
            Value::from_json(json.clone()),
            Err(JsonError::NestingTooDeep)
        );
        prop_assert_eq!(
            Value::try_from(&json),
            Err(JsonError::NestingTooDeep)
        );
    }
}
