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
//! OpenUI model cannot (non-finite or unrepresentable numbers). JSON numbers
//! that map exactly onto finite `f64` values round-trip, and object keys keep
//! their insertion order.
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

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

/// Failure converting between OpenUI values and JSON numbers or values.
///
/// Conversion into JSON is always representable for a valid `Value`; the
/// checked direction rejects JSON inputs that cannot be represented exactly in
/// the finite OpenUI value model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum JsonError {
    /// A non-finite floating-point value cannot be represented.
    NonFiniteNumber,
    /// A JSON integer cannot be represented exactly as a finite `f64`.
    UnrepresentableNumber,
}

impl fmt::Display for JsonError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NonFiniteNumber => "number is not finite and cannot be represented",
            Self::UnrepresentableNumber => "number cannot be represented exactly as a finite f64",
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
        if value > 0.0 && value < 18_446_744_073_709_551_616.0 {
            return Some(serde_json::Number::from(value as u64));
        }
        if value < 0.0 && value >= -9_223_372_036_854_775_808.0 {
            return Some(serde_json::Number::from(value as i64));
        }
    }
    serde_json::Number::from_f64(value)
}
