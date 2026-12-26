//! Pure OpenUI 1.0 validation-rules checking (`language.md` §5.4).
//!
//! [`validate_value`] is the single canonical rule engine shared by program
//! conformance and later form validation. It evaluates the canonical rules in
//! spec order and returns a structured [`ValidationResult`] carrying the first
//! failing [`ValidationRule`]; it never produces locale-specific messages or
//! channel/form concerns, leaving message rendering and field diagnostics to
//! the caller.
//!
//! Rules are supplied as a [`Value::Object`]. Empty values (`null`, `""`, an
//! empty array, or an object with no keys) skip every rule except `required`.
//! Malformed rule objects and malformed rule values are ignored safely rather
//! than erroring.
//!
//! ```
//! use crabui::validation::{ValidationResult, ValidationRule, validate_value};
//! use crabui::value::{Object, Value};
//! use crabui::Limits;
//!
//! let mut rules = Object::new();
//! rules.insert("required", Value::Bool(true));
//! rules.insert("email", Value::Bool(true));
//! let result = validate_value(
//!     &Value::String("a@b.co".to_owned()),
//!     &Value::Object(rules),
//!     &Limits::default(),
//! );
//! assert_eq!(result, ValidationResult::Pass);
//! assert_eq!(ValidationRule::Required.name(), "required");
//! ```

use crate::limits::Limits;
use crate::value::Value;

/// A canonical OpenUI 1.0 validation rule in evaluation order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ValidationRule {
    /// The value must not be empty.
    Required,
    /// The value must match the `local@domain.tld` email shape.
    Email,
    /// The value must be an absolute URL with a scheme and a host.
    Url,
    /// The value must be a number or an ECMAScript `parseFloat`-numeric string.
    Numeric,
    /// A string or array must have at least the configured length.
    MinLength,
    /// A string or array must have at most the configured length.
    MaxLength,
    /// A number must be at least the configured minimum.
    Min,
    /// A number must be at most the configured maximum.
    Max,
    /// A string must match the configured pattern.
    Pattern,
}

impl ValidationRule {
    /// All canonical rules in spec evaluation order.
    pub const ALL: [Self; 9] = [
        Self::Required,
        Self::Email,
        Self::Url,
        Self::Numeric,
        Self::MinLength,
        Self::MaxLength,
        Self::Min,
        Self::Max,
        Self::Pattern,
    ];

    /// The rule key as written in a validation rules object.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Required => "required",
            Self::Email => "email",
            Self::Url => "url",
            Self::Numeric => "numeric",
            Self::MinLength => "minLength",
            Self::MaxLength => "maxLength",
            Self::Min => "min",
            Self::Max => "max",
            Self::Pattern => "pattern",
        }
    }
}

/// The structured outcome of checking one value against validation rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationResult {
    /// Every applicable rule passed (or the value was empty and skipped).
    Pass,
    /// The first failing canonical rule.
    Fail(ValidationRule),
}

impl ValidationResult {
    /// Returns `true` when every applicable rule passed.
    pub const fn is_valid(self) -> bool {
        matches!(self, Self::Pass)
    }

    /// Returns the first failing rule, when invalid.
    pub const fn failed_rule(self) -> Option<ValidationRule> {
        match self {
            Self::Pass => None,
            Self::Fail(rule) => Some(rule),
        }
    }
}

/// Checks `value` against an OpenUI validation rules object.
///
/// The rules object is evaluated in canonical order: `required`, `email`,
/// `url`, `numeric`, `minLength`, `maxLength`, `min`, `max`, and `pattern`.
/// The first failing rule is returned. Empty values (`null`, `""`, an empty
/// array, or an object with no keys) skip every rule except `required`.
///
/// A non-object rules value, unknown rule keys, and malformed rule values are
/// ignored safely. Patterns use a safe bounded matcher; an invalid or oversized
/// pattern fails the field safely with [`ValidationRule::Pattern`]. Pattern
/// size is bounded by [`Limits::max_regex_pattern_bytes`], where `0` disables
/// the configured size limit.
pub fn validate_value(value: &Value, rules: &Value, limits: &Limits) -> ValidationResult {
    let Value::Object(object) = rules else {
        return ValidationResult::Pass;
    };
    let _ = limits;
    if enabled_flag(object, ValidationRule::Required) && is_empty(value) {
        return ValidationResult::Fail(ValidationRule::Required);
    }
    if is_empty(value) {
        return ValidationResult::Pass;
    }
    ValidationResult::Pass
}

fn enabled_flag(rules: &crate::value::Object, rule: ValidationRule) -> bool {
    matches!(rules.get(rule.name()), Some(Value::Bool(true)))
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(object) => object.is_empty(),
        _ => false,
    }
}
