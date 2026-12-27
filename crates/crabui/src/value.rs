//! Finite plain-data values shared by parsing, evaluation, and hosts.
//!
//! OpenUI Lang values are null, booleans, finite numbers, strings, arrays, and
//! insertion-ordered objects. [`Value`] is the public plain-data enum,
//! [`Number`] enforces the finite-only numeric invariant, and [`Object`]
//! preserves insertion order while hiding its backing map. Content produced by
//! the evaluator stays in plain data; internal component, action, and binding
//! nodes never appear here.
//!
//! JSON conversions are checked where the JSON model can hold values the
//! OpenUI model cannot (non-finite or unrepresentable numbers, and nesting
//! deeper than [`MAX_JSON_NESTING_DEPTH`]); serde serialization and
//! deserialization enforce the same nesting bound. JSON numbers that map
//! exactly onto finite `f64` values round-trip, and object keys keep their
//! insertion order.
//!
//! ```
//! use crabui::value::{Number, Value};
//!
//! let number = Number::new(1.5).expect("finite");
//! let value = Value::Number(number);
//! assert_eq!(
//!     serde_json::to_string(&value).expect("serialize value"),
//!     "1.5"
//! );
//! ```

use std::cmp::Ordering;
use std::fmt;

use indexmap::IndexMap;
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Deserialize, Serialize, Serializer};

/// Maximum number of nested containers accepted by JSON conversion,
/// serialization, and deserialization.
///
/// A leaf value sits at depth zero; each enclosing array or object adds one
/// container level. Inputs or values nested deeper than this bound are rejected
/// with [`JsonError::NestingTooDeep`] instead of recursing without bound;
/// `Value::to_json` conversion is iterative and accepts any finite depth, while
/// serde `Serialize` and `Deserialize` enforce this bound.
pub const MAX_JSON_NESTING_DEPTH: usize = 128;

/// Failure converting between OpenUI values and JSON numbers or values.
///
/// Conversion into JSON is always representable for a valid `Value`; the
/// checked direction rejects JSON inputs that cannot be represented exactly in
/// the finite OpenUI value model or nested beyond the conversion bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum JsonError {
    /// A non-finite floating-point value cannot be represented.
    NonFiniteNumber,
    /// A JSON integer cannot be represented exactly as a finite `f64`.
    UnrepresentableNumber,
    /// A JSON value nests deeper than [`MAX_JSON_NESTING_DEPTH`] containers.
    NestingTooDeep,
}

impl fmt::Display for JsonError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NonFiniteNumber => "number is not finite and cannot be represented",
            Self::UnrepresentableNumber => "number cannot be represented exactly as a finite f64",
            Self::NestingTooDeep => "value nesting exceeds the maximum conversion depth",
        })
    }
}

impl std::error::Error for JsonError {}

/// A finite numeric value.
///
/// OpenUI numbers follow ECMAScript `Number`, which has no distinct integer
/// type and never exposes `NaN` or infinities. `Number` wraps a finite `f64`
/// and can only be constructed through checked public APIs; non-finite values
/// are rejected by [`Number::new`] and `TryFrom<f64>` (or collapsed to
/// [`Value::Null`] by [`Value::from_f64`]).
///
/// Equality and ordering use numeric `f64` comparison over finite values, so
/// `-0.0` and `0.0` compare equal and ordering is total.
///
/// ```
/// use crabui::value::Number;
///
/// let number = Number::new(2.5).expect("finite");
/// assert_eq!(number.as_f64(), 2.5);
/// assert!(Number::new(f64::NAN).is_none());
/// assert!(Number::new(f64::INFINITY).is_none());
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Number(f64);

impl Number {
    /// Creates a finite number, returning `None` for `NaN` or infinities.
    pub fn new(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self(value))
    }

    /// Returns the underlying finite `f64`.
    pub fn as_f64(&self) -> f64 {
        self.0
    }

    /// Converts a `serde_json` number, requiring exact finite representation.
    ///
    /// JSON integers outside the range exactly representable as `f64` are
    /// rejected rather than rounded.
    pub fn from_json(number: serde_json::Number) -> Result<Self, JsonError> {
        json_number_to_f64(&number).map(Self)
    }

    /// Converts this number to a canonical `serde_json` number.
    ///
    /// Integral values in the signed or unsigned 64-bit ranges are encoded as
    /// JSON integers (with `-0.0` encoded as `0`), avoiding an unnecessary
    /// fractional representation such as `1.0`.
    pub fn to_json(&self) -> serde_json::Number {
        f64_to_json_number(self.0).expect("Number invariant: value is finite")
    }
}

impl TryFrom<f64> for Number {
    type Error = JsonError;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(JsonError::NonFiniteNumber)
    }
}

impl From<Number> for f64 {
    fn from(number: Number) -> Self {
        number.0
    }
}

impl PartialEq for Number {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for Number {}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Number {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.partial_cmp(&other.0).unwrap_or(Ordering::Equal)
    }
}

impl TryFrom<serde_json::Number> for Number {
    type Error = JsonError;

    fn try_from(number: serde_json::Number) -> Result<Self, Self::Error> {
        Self::from_json(number)
    }
}

impl From<Number> for serde_json::Number {
    fn from(number: Number) -> Self {
        number.to_json()
    }
}

impl Serialize for Number {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.to_json().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct NumberVisitor;

        impl Visitor<'_> for NumberVisitor {
            type Value = Number;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a finite number")
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                f64_from_i64(value)
                    .map(Number)
                    .ok_or_else(|| E::custom(JsonError::UnrepresentableNumber))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                f64_from_u64(value)
                    .map(Number)
                    .ok_or_else(|| E::custom(JsonError::UnrepresentableNumber))
            }

            fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Number::new(value).ok_or_else(|| E::custom(JsonError::NonFiniteNumber))
            }
        }

        deserializer.deserialize_any(NumberVisitor)
    }
}

fn f64_from_i64(value: i64) -> Option<f64> {
    let float = value as f64;
    (float as i128 == i128::from(value)).then_some(float)
}

fn f64_from_u64(value: u64) -> Option<f64> {
    let float = value as f64;
    (float as u128 == u128::from(value)).then_some(float)
}

fn json_number_to_f64(number: &serde_json::Number) -> Result<f64, JsonError> {
    if let Some(integer) = number.as_i64() {
        f64_from_i64(integer).ok_or(JsonError::UnrepresentableNumber)
    } else if let Some(integer) = number.as_u64() {
        f64_from_u64(integer).ok_or(JsonError::UnrepresentableNumber)
    } else if let Some(float) = number.as_f64() {
        if float.is_finite() {
            Ok(float)
        } else {
            Err(JsonError::NonFiniteNumber)
        }
    } else {
        Err(JsonError::UnrepresentableNumber)
    }
}

fn f64_to_json_number(value: f64) -> Option<serde_json::Number> {
    if !value.is_finite() {
        return None;
    }
    if value == 0.0 {
        return Some(serde_json::Number::from(0_u64));
    }
    if value.fract() == 0.0 {
        if (0.0..18_446_744_073_709_551_616.0).contains(&value) {
            return Some(serde_json::Number::from(value as u64));
        }
        if (-9_223_372_036_854_775_808.0..0.0).contains(&value) {
            return Some(serde_json::Number::from(value as i64));
        }
    }
    serde_json::Number::from_f64(value)
}

/// A plain-data OpenUI value.
///
/// `Value` is the finite value vocabulary shared by evaluation, state, tool
/// payloads, and host APIs. Component instances, action expressions, and
/// bindings are evaluator internals and never appear as `Value` variants.
///
/// ```
/// use crabui::value::{Number, Object, Value};
///
/// let mut object = Object::new();
/// object.insert("count", Value::Number(Number::new(2.0).expect("finite")));
/// let value = Value::Object(object);
/// assert_eq!(
///     serde_json::to_string(&value).expect("serialize value"),
///     r#"{"count":2}"#
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Value {
    /// JSON-like null.
    Null,
    /// Boolean value.
    Bool(bool),
    /// Finite numeric value.
    Number(Number),
    /// UTF-8 string value.
    String(String),
    /// Ordered sequence of values.
    Array(Vec<Value>),
    /// Insertion-ordered key/value map.
    Object(Object),
}

impl Value {
    /// Creates a numeric value, collapsing non-finite inputs to [`Value::Null`].
    ///
    /// OpenUI 1.0 evaluation collapses non-finite numeric results to null
    /// (ADR 0005), so this constructor mirrors that rule for hosts and
    /// evaluators constructing values from raw `f64` results.
    pub fn from_f64(value: f64) -> Self {
        match Number::new(value) {
            Some(number) => Self::Number(number),
            None => Self::Null,
        }
    }

    /// Converts a `serde_json` value, checking numbers, bounding nesting, and
    /// preserving object key order.
    ///
    /// Inputs nested deeper than [`MAX_JSON_NESTING_DEPTH`] containers return
    /// [`JsonError::NestingTooDeep`] without recursing on the input tree.
    pub fn from_json(value: serde_json::Value) -> Result<Self, JsonError> {
        let converted = value_ref_from_json(&value);
        if converted.is_err() {
            drop_json_iteratively(value);
        }
        converted
    }

    /// Converts this value to a `serde_json` value, preserving object key
    /// order and encoding integral numbers canonically.
    pub fn to_json(&self) -> serde_json::Value {
        value_to_json_ref(self)
    }
}

impl TryFrom<serde_json::Value> for Value {
    type Error = JsonError;

    fn try_from(value: serde_json::Value) -> Result<Self, Self::Error> {
        Self::from_json(value)
    }
}

impl TryFrom<&serde_json::Value> for Value {
    type Error = JsonError;

    fn try_from(value: &serde_json::Value) -> Result<Self, Self::Error> {
        value_ref_from_json(value)
    }
}

impl From<Value> for serde_json::Value {
    fn from(value: Value) -> Self {
        value_to_json_ref(&value)
    }
}

impl From<&Value> for serde_json::Value {
    fn from(value: &Value) -> Self {
        value_to_json_ref(value)
    }
}

/// An insertion-ordered map of string keys to [`Value`]s.
///
/// `Object` preserves insertion order for iteration and serialization, keeps
/// the position of an existing key when its value is overwritten, and hides
/// its backing map implementation. Equality compares keys and values in
/// insertion order.
///
/// ```
/// use crabui::value::{Number, Object, Value};
///
/// let mut object = Object::new();
/// object.insert("b", Value::Number(Number::new(2.0).expect("finite")));
/// object.insert("a", Value::Number(Number::new(1.0).expect("finite")));
/// assert_eq!(object.keys().collect::<Vec<_>>(), vec!["b", "a"]);
/// assert_eq!(
///     serde_json::to_string(&object).expect("serialize object"),
///     r#"{"b":2,"a":1}"#
/// );
/// ```
#[derive(Debug, Clone, Default)]
pub struct Object {
    entries: IndexMap<String, Value>,
}

impl Object {
    /// Creates an empty object.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty object with room for at least `capacity` entries.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: IndexMap::with_capacity(capacity),
        }
    }

    /// Number of entries in the object.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when the object has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns `true` when `key` is present.
    pub fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// Gets the value for `key`.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries.get(key)
    }

    /// Gets a mutable reference to the value for `key`.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.entries.get_mut(key)
    }

    /// Inserts a key/value pair, returning any replaced value.
    ///
    /// Overwriting an existing key keeps its original insertion position.
    pub fn insert(&mut self, key: impl Into<String>, value: Value) -> Option<Value> {
        self.entries.insert(key.into(), value)
    }

    /// Removes `key`, preserving the order of remaining entries.
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        self.entries.shift_remove(key)
    }

    /// Removes every entry.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Iterates over entries in insertion order.
    pub fn iter(&self) -> Iter<'_> {
        Iter {
            inner: self.entries.iter(),
        }
    }

    /// Iterates mutably over entries in insertion order.
    pub fn iter_mut(&mut self) -> IterMut<'_> {
        IterMut {
            inner: self.entries.iter_mut(),
        }
    }

    /// Iterates over keys in insertion order.
    pub fn keys(&self) -> impl Iterator<Item = &str> + '_ {
        self.entries.keys().map(String::as_str)
    }

    /// Iterates over values in insertion order.
    pub fn values(&self) -> impl Iterator<Item = &Value> + '_ {
        self.entries.values()
    }

    /// Converts a `serde_json` map into an object, checking every value and
    /// bounding nesting.
    pub fn from_json(map: serde_json::Map<String, serde_json::Value>) -> Result<Self, JsonError> {
        let converted = object_ref_from_json_at(&map, 0);
        if converted.is_err() {
            drop_json_iteratively(serde_json::Value::Object(map));
        }
        converted
    }

    /// Converts this object to a `serde_json` map in insertion order.
    pub fn to_json(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut map = serde_json::Map::with_capacity(self.len());
        for (key, value) in self.iter() {
            map.insert(key.to_owned(), value_to_json_ref(value));
        }
        map
    }
}

impl PartialEq for Object {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self.iter().zip(other.iter()).all(
                |((left_key, left_value), (right_key, right_value))| {
                    left_key == right_key && left_value == right_value
                },
            )
    }
}

impl Eq for Object {}

impl FromIterator<(String, Value)> for Object {
    fn from_iter<T: IntoIterator<Item = (String, Value)>>(iter: T) -> Self {
        let mut object = Self::new();
        object.extend(iter);
        object
    }
}

impl Extend<(String, Value)> for Object {
    fn extend<T: IntoIterator<Item = (String, Value)>>(&mut self, iter: T) {
        for (key, value) in iter {
            self.insert(key, value);
        }
    }
}

impl<'a> IntoIterator for &'a Object {
    type Item = (&'a str, &'a Value);
    type IntoIter = Iter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Object {
    type Item = (&'a str, &'a mut Value);
    type IntoIter = IterMut<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl IntoIterator for Object {
    type Item = (String, Value);
    type IntoIter = IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        IntoIter {
            inner: self.entries.into_iter(),
        }
    }
}

/// Iterator over borrowed [`Object`] entries in insertion order.
#[derive(Debug)]
pub struct Iter<'a> {
    inner: indexmap::map::Iter<'a, String, Value>,
}

impl<'a> Iterator for Iter<'a> {
    type Item = (&'a str, &'a Value);

    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next().map(|(key, value)| (key.as_str(), value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl ExactSizeIterator for Iter<'_> {
    fn len(&self) -> usize {
        self.inner.len()
    }
}

impl DoubleEndedIterator for Iter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner
            .next_back()
            .map(|(key, value)| (key.as_str(), value))
    }
}

impl std::iter::FusedIterator for Iter<'_> {}

/// Iterator over mutable borrowed [`Object`] entries in insertion order.
#[derive(Debug)]
pub struct IterMut<'a> {
    inner: indexmap::map::IterMut<'a, String, Value>,
}

impl<'a> Iterator for IterMut<'a> {
    type Item = (&'a str, &'a mut Value);

    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next().map(|(key, value)| (key.as_str(), value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl ExactSizeIterator for IterMut<'_> {
    fn len(&self) -> usize {
        self.inner.len()
    }
}

impl DoubleEndedIterator for IterMut<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner
            .next_back()
            .map(|(key, value)| (key.as_str(), value))
    }
}

impl std::iter::FusedIterator for IterMut<'_> {}

/// Iterator over owned [`Object`] entries in insertion order.
#[derive(Debug)]
pub struct IntoIter {
    inner: indexmap::map::IntoIter<String, Value>,
}

impl Iterator for IntoIter {
    type Item = (String, Value);

    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl ExactSizeIterator for IntoIter {
    fn len(&self) -> usize {
        self.inner.len()
    }
}

impl DoubleEndedIterator for IntoIter {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner.next_back()
    }
}

impl std::iter::FusedIterator for IntoIter {}

impl Serialize for Object {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(self.len()))?;
        for (key, value) in self.iter() {
            map.serialize_entry(key, &ValueSerialize { value, depth: 1 })?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Object {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ObjectVisitor;

        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = Object;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a map of string keys to OpenUI values")
            }

            fn visit_map<A>(self, mut access: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut object = Object::with_capacity(access.size_hint().unwrap_or(0));
                while let Some(key) = access.next_key::<String>()? {
                    let value = access.next_value_seed(ValueSeed { depth: 1 })?;
                    object.insert(key, value);
                }
                Ok(object)
            }
        }

        deserializer.deserialize_map(ObjectVisitor)
    }
}

impl Serialize for Value {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        ValueSerialize {
            value: self,
            depth: 0,
        }
        .serialize(serializer)
    }
}

struct ValueSerialize<'a> {
    value: &'a Value,
    depth: usize,
}

impl Serialize for ValueSerialize<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self.value {
            Value::Null => serializer.serialize_unit(),
            Value::Bool(value) => serializer.serialize_bool(*value),
            Value::Number(value) => value.serialize(serializer),
            Value::String(value) => serializer.serialize_str(value),
            Value::Array(values) => {
                if self.depth >= MAX_JSON_NESTING_DEPTH {
                    return Err(<S::Error as serde::ser::Error>::custom(
                        JsonError::NestingTooDeep,
                    ));
                }
                let mut sequence = serializer.serialize_seq(Some(values.len()))?;
                for value in values {
                    sequence.serialize_element(&ValueSerialize {
                        value,
                        depth: self.depth + 1,
                    })?;
                }
                sequence.end()
            }
            Value::Object(object) => {
                if self.depth >= MAX_JSON_NESTING_DEPTH {
                    return Err(<S::Error as serde::ser::Error>::custom(
                        JsonError::NestingTooDeep,
                    ));
                }
                let mut map = serializer.serialize_map(Some(object.len()))?;
                for (key, value) in object.iter() {
                    map.serialize_entry(
                        key,
                        &ValueSerialize {
                            value,
                            depth: self.depth + 1,
                        },
                    )?;
                }
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(ValueVisitor { depth: 0 })
    }
}

struct ValueSeed {
    depth: usize,
}

impl<'de> DeserializeSeed<'de> for ValueSeed {
    type Value = Value;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(ValueVisitor { depth: self.depth })
    }
}

struct ValueVisitor {
    depth: usize,
}

impl<'de> Visitor<'de> for ValueVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an OpenUI value")
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(Value::Null)
    }

    fn visit_none<E>(self) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(Value::Null)
    }

    fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(self)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        f64_from_i64(value)
            .map(|value| Value::Number(Number(value)))
            .ok_or_else(|| E::custom(JsonError::UnrepresentableNumber))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        f64_from_u64(value)
            .map(|value| Value::Number(Number(value)))
            .ok_or_else(|| E::custom(JsonError::UnrepresentableNumber))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Number::new(value)
            .map(Value::Number)
            .ok_or_else(|| E::custom(JsonError::NonFiniteNumber))
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(Value::String(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(Value::String(value))
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        if self.depth >= MAX_JSON_NESTING_DEPTH {
            return Err(de::Error::custom(JsonError::NestingTooDeep));
        }
        let depth = self.depth + 1;
        let mut values = Vec::with_capacity(sequence.size_hint().unwrap_or(0));
        while let Some(value) = sequence.next_element_seed(ValueSeed { depth })? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A>(self, mut access: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        if self.depth >= MAX_JSON_NESTING_DEPTH {
            return Err(de::Error::custom(JsonError::NestingTooDeep));
        }
        let depth = self.depth + 1;
        let mut object = Object::with_capacity(access.size_hint().unwrap_or(0));
        while let Some(key) = access.next_key::<String>()? {
            let value = access.next_value_seed(ValueSeed { depth })?;
            object.insert(key, value);
        }
        Ok(Value::Object(object))
    }
}

fn drop_json_iteratively(value: serde_json::Value) {
    let mut stack = vec![value];
    while let Some(value) = stack.pop() {
        match value {
            serde_json::Value::Array(items) => stack.extend(items),
            serde_json::Value::Object(map) => {
                for (_, child) in map {
                    stack.push(child);
                }
            }
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_) => {}
        }
    }
}

fn value_ref_from_json(value: &serde_json::Value) -> Result<Value, JsonError> {
    value_ref_from_json_at(value, 0)
}

fn value_ref_from_json_at(value: &serde_json::Value, depth: usize) -> Result<Value, JsonError> {
    match value {
        serde_json::Value::Null => Ok(Value::Null),
        serde_json::Value::Bool(value) => Ok(Value::Bool(*value)),
        serde_json::Value::Number(value) => Number::try_from(value.clone()).map(Value::Number),
        serde_json::Value::String(value) => Ok(Value::String(value.clone())),
        serde_json::Value::Array(values) => {
            if depth >= MAX_JSON_NESTING_DEPTH {
                return Err(JsonError::NestingTooDeep);
            }
            let child_depth = depth + 1;
            values
                .iter()
                .map(|value| value_ref_from_json_at(value, child_depth))
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array)
        }
        serde_json::Value::Object(map) => object_ref_from_json_at(map, depth).map(Value::Object),
    }
}

fn object_ref_from_json_at(
    map: &serde_json::Map<String, serde_json::Value>,
    depth: usize,
) -> Result<Object, JsonError> {
    if depth >= MAX_JSON_NESTING_DEPTH {
        return Err(JsonError::NestingTooDeep);
    }
    let child_depth = depth + 1;
    let mut object = Object::with_capacity(map.len());
    for (key, value) in map {
        object.insert(key.clone(), value_ref_from_json_at(value, child_depth)?);
    }
    Ok(object)
}

enum ToJsonTask<'a> {
    Value(&'a Value),
    Array(usize),
    Object(&'a Object),
}

fn value_to_json_ref(value: &Value) -> serde_json::Value {
    let mut tasks = vec![ToJsonTask::Value(value)];
    let mut outputs: Vec<serde_json::Value> = Vec::new();
    while let Some(task) = tasks.pop() {
        match task {
            ToJsonTask::Value(Value::Null) => outputs.push(serde_json::Value::Null),
            ToJsonTask::Value(Value::Bool(value)) => {
                outputs.push(serde_json::Value::Bool(*value));
            }
            ToJsonTask::Value(Value::Number(value)) => {
                outputs.push(serde_json::Value::Number(value.to_json()));
            }
            ToJsonTask::Value(Value::String(value)) => {
                outputs.push(serde_json::Value::String(value.clone()));
            }
            ToJsonTask::Value(Value::Array(values)) => {
                tasks.push(ToJsonTask::Array(values.len()));
                for child in values.iter().rev() {
                    tasks.push(ToJsonTask::Value(child));
                }
            }
            ToJsonTask::Value(Value::Object(object)) => {
                tasks.push(ToJsonTask::Object(object));
                for (_, child) in object.iter().rev() {
                    tasks.push(ToJsonTask::Value(child));
                }
            }
            ToJsonTask::Array(len) => {
                let start = outputs.len() - len;
                let items = outputs.split_off(start);
                outputs.push(serde_json::Value::Array(items));
            }
            ToJsonTask::Object(object) => {
                let start = outputs.len() - object.len();
                let values = outputs.split_off(start);
                let mut map = serde_json::Map::with_capacity(object.len());
                for ((key, _), value) in object.iter().zip(values) {
                    map.insert(key.to_owned(), value);
                }
                outputs.push(serde_json::Value::Object(map));
            }
        }
    }
    outputs.pop().unwrap_or(serde_json::Value::Null)
}

impl TryFrom<serde_json::Map<String, serde_json::Value>> for Object {
    type Error = JsonError;

    fn try_from(map: serde_json::Map<String, serde_json::Value>) -> Result<Self, Self::Error> {
        Self::from_json(map)
    }
}

impl TryFrom<&serde_json::Map<String, serde_json::Value>> for Object {
    type Error = JsonError;

    fn try_from(map: &serde_json::Map<String, serde_json::Value>) -> Result<Self, Self::Error> {
        object_ref_from_json_at(map, 0)
    }
}

impl From<Object> for serde_json::Map<String, serde_json::Value> {
    fn from(object: Object) -> Self {
        object.to_json()
    }
}

impl From<&Object> for serde_json::Map<String, serde_json::Value> {
    fn from(object: &Object) -> Self {
        object.to_json()
    }
}
