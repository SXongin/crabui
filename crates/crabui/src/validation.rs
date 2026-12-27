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
    if enabled_flag(object, ValidationRule::Required) && is_empty(value) {
        return ValidationResult::Fail(ValidationRule::Required);
    }
    if is_empty(value) {
        return ValidationResult::Pass;
    }
    if enabled_flag(object, ValidationRule::Email) && !is_email(value) {
        return ValidationResult::Fail(ValidationRule::Email);
    }
    if enabled_flag(object, ValidationRule::Url) && !is_url(value) {
        return ValidationResult::Fail(ValidationRule::Url);
    }
    if enabled_flag(object, ValidationRule::Numeric) && !is_numeric(value) {
        return ValidationResult::Fail(ValidationRule::Numeric);
    }
    if let Some(minimum) = length_bound(object, ValidationRule::MinLength) {
        if !length_of(value).is_some_and(|length| length as f64 >= minimum) {
            return ValidationResult::Fail(ValidationRule::MinLength);
        }
    }
    if let Some(maximum) = length_bound(object, ValidationRule::MaxLength) {
        if !length_of(value).is_some_and(|length| length as f64 <= maximum) {
            return ValidationResult::Fail(ValidationRule::MaxLength);
        }
    }
    if let Some(minimum) = number_bound(object, ValidationRule::Min) {
        if !matches!(value, Value::Number(value) if value.as_f64() >= minimum) {
            return ValidationResult::Fail(ValidationRule::Min);
        }
    }
    if let Some(maximum) = number_bound(object, ValidationRule::Max) {
        if !matches!(value, Value::Number(value) if value.as_f64() <= maximum) {
            return ValidationResult::Fail(ValidationRule::Max);
        }
    }
    if let Some(pattern) = pattern_rule(object) {
        if !matches_pattern(value, pattern, limits) {
            return ValidationResult::Fail(ValidationRule::Pattern);
        }
    }
    ValidationResult::Pass
}

fn pattern_rule(rules: &crate::value::Object) -> Option<&str> {
    match rules.get(ValidationRule::Pattern.name()) {
        Some(Value::String(pattern)) => Some(pattern.as_str()),
        _ => None,
    }
}

fn matches_pattern(value: &Value, pattern: &str, limits: &Limits) -> bool {
    let Value::String(text) = value else {
        return false;
    };
    pattern_matches_text(text, pattern, limits)
}

/// Checks whether `text` matches an ECMAScript-compatible `pattern` using the
/// same safe bounded matcher as validation rules.
pub(crate) fn pattern_matches_text(text: &str, pattern: &str, limits: &Limits) -> bool {
    let max_bytes = limits.max_regex_pattern_bytes();
    if max_bytes > 0 && pattern.len() > max_bytes {
        return false;
    }
    let Some(translated) = translate_ecmascript_pattern(pattern) else {
        return false;
    };
    match regex::RegexBuilder::new(&translated).build() {
        Ok(regex) => regex.is_match(text),
        Err(_) => false,
    }
}

const ECMA_SPACE_CLASS: &str = "\\t\\n\\u{000B}\\f\\r \\u{00A0}\\u{1680}\\u{2000}-\\u{200A}\\u{2028}\\u{2029}\\u{202F}\\u{205F}\\u{3000}\\u{FEFF}";

/// Translates the ECMAScript-compatible pattern subset into Rust regex syntax.
///
/// Returns `None` for constructs that cannot be mapped without risking a
/// silent Rust-regex divergence, so callers fail the field safely.
fn translate_ecmascript_pattern(pattern: &str) -> Option<String> {
    let characters: Vec<char> = pattern.chars().collect();
    let mut output = String::with_capacity(pattern.len());
    let mut index = 0usize;
    let mut in_class = false;
    let mut previous_atom: Option<ClassAtomKind> = None;
    while index < characters.len() {
        let character = characters[index];
        if character == '\\' {
            if index + 1 >= characters.len() {
                return None;
            }
            let escaped = characters[index + 1];
            if in_class {
                previous_atom = Some(if matches!(escaped, 'd' | 'D' | 'w' | 'W' | 's' | 'S') {
                    ClassAtomKind::ClassSet
                } else {
                    ClassAtomKind::Char
                });
            }
            match escaped {
                'd' => push_shorthand(&mut output, false, "0-9"),
                'D' => push_shorthand(&mut output, true, "0-9"),
                'w' => push_shorthand(&mut output, false, "0-9A-Za-z_"),
                'W' => push_shorthand(&mut output, true, "0-9A-Za-z_"),
                's' => push_shorthand(&mut output, false, ECMA_SPACE_CLASS),
                'S' => push_shorthand(&mut output, true, ECMA_SPACE_CLASS),
                'b' if in_class => output.push_str("\\u{0008}"),
                'b' => output.push_str("(?-u:\\b)"),
                'B' if in_class => return None,
                'B' => output.push_str("(?-u:\\B)"),
                'x' => {
                    if index + 3 < characters.len()
                        && characters[index + 2].is_ascii_hexdigit()
                        && characters[index + 3].is_ascii_hexdigit()
                    {
                        output.push_str("\\x");
                        output.push(characters[index + 2]);
                        output.push(characters[index + 3]);
                        index += 4;
                        continue;
                    }
                    return None;
                }
                'u' => {
                    if index + 2 < characters.len() && characters[index + 2] == '{' {
                        output.push_str("\\u");
                        index += 2;
                        continue;
                    }
                    if index + 5 < characters.len()
                        && characters[index + 2..index + 6]
                            .iter()
                            .all(|character| character.is_ascii_hexdigit())
                    {
                        output.push_str("\\u{");
                        for digit in &characters[index + 2..index + 6] {
                            output.push(*digit);
                        }
                        output.push('}');
                        index += 6;
                        continue;
                    }
                    return None;
                }
                '/' => output.push('/'),
                // Rust-only escapes with different ECMAScript meanings fail
                // safely instead of silently compiling as Rust syntax.
                'A' | 'z' | 'a' | 'e' | 'p' | 'P' | 'U' => return None,
                other => {
                    output.push('\\');
                    output.push(other);
                }
            }
            index += 2;
            continue;
        }
        if in_class {
            match character {
                ']' => {
                    in_class = false;
                    previous_atom = None;
                    output.push(']');
                }
                '[' => {
                    output.push_str("\\[");
                    previous_atom = Some(ClassAtomKind::Char);
                }
                '-' if index + 1 < characters.len() && characters[index + 1] == '-' => {
                    if index + 2 < characters.len() && characters[index + 2] == '-' {
                        return None;
                    }
                    output.push_str("[-][-]");
                    previous_atom = Some(ClassAtomKind::Char);
                    index += 2;
                    continue;
                }
                '-' => {
                    let next_index = index + 1;
                    let next_is_end =
                        next_index >= characters.len() || characters[next_index] == ']';
                    if !next_is_end
                        && previous_atom.is_some()
                        && (previous_atom == Some(ClassAtomKind::ClassSet)
                            || class_set_escape_at(&characters, next_index))
                    {
                        return None;
                    }
                    output.push('-');
                    previous_atom = Some(ClassAtomKind::Char);
                }
                '&' if index + 1 < characters.len() && characters[index + 1] == '&' => {
                    output.push_str("[&][&]");
                    previous_atom = Some(ClassAtomKind::Char);
                    index += 2;
                    continue;
                }
                '~' if index + 1 < characters.len() && characters[index + 1] == '~' => {
                    output.push_str("[~][~]");
                    previous_atom = Some(ClassAtomKind::Char);
                    index += 2;
                    continue;
                }
                _ => {
                    output.push(character);
                    previous_atom = Some(ClassAtomKind::Char);
                }
            }
            index += 1;
            continue;
        }
        match character {
            '[' => {
                in_class = true;
                previous_atom = None;
                output.push(character);
            }
            ']' => output.push_str("\\]"),
            '.' => output.push_str("[^\\n\\r\\u{2028}\\u{2029}]"),
            '(' => {
                if index + 1 < characters.len() && characters[index + 1] == '?' {
                    if index + 2 >= characters.len() {
                        return None;
                    }
                    match characters[index + 2] {
                        ':' => {
                            output.push_str("(?:");
                            index += 3;
                            continue;
                        }
                        '=' | '!' => return None,
                        '<' => {
                            if index + 3 >= characters.len()
                                || matches!(characters[index + 3], '=' | '!')
                            {
                                return None;
                            }
                            output.push_str("(?P<");
                            index += 3;
                            continue;
                        }
                        _ => return None,
                    }
                }
                output.push(character);
            }
            _ => output.push(character),
        }
        index += 1;
    }
    if in_class { None } else { Some(output) }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClassAtomKind {
    Char,
    ClassSet,
}

fn class_set_escape_at(characters: &[char], index: usize) -> bool {
    matches!(characters.get(index), Some(&'\\'))
        && characters
            .get(index + 1)
            .is_some_and(|character| matches!(*character, 'd' | 'D' | 'w' | 'W' | 's' | 'S'))
}

fn push_shorthand(output: &mut String, negated: bool, content: &str) {
    output.push('[');
    if negated {
        output.push('^');
    }
    output.push_str(content);
    output.push(']');
}

fn length_bound(rules: &crate::value::Object, rule: ValidationRule) -> Option<f64> {
    let Some(Value::Number(number)) = rules.get(rule.name()) else {
        return None;
    };
    let bound = number.as_f64();
    (bound >= 0.0 && bound.fract() == 0.0).then_some(bound)
}

fn number_bound(rules: &crate::value::Object, rule: ValidationRule) -> Option<f64> {
    match rules.get(rule.name()) {
        Some(Value::Number(number)) => Some(number.as_f64()),
        _ => None,
    }
}

fn length_of(value: &Value) -> Option<usize> {
    match value {
        Value::String(text) => Some(text.chars().count()),
        Value::Array(items) => Some(items.len()),
        _ => None,
    }
}

fn is_numeric(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::String(text) => {
            !text.trim_matches(is_ecma_whitespace).is_empty() && ecma_parse_float_is_not_nan(text)
        }
        _ => false,
    }
}

fn ecma_parse_float_is_not_nan(text: &str) -> bool {
    let trimmed = text.trim_start_matches(is_ecma_whitespace);
    let unsigned = trimmed
        .strip_prefix('+')
        .or_else(|| trimmed.strip_prefix('-'))
        .unwrap_or(trimmed);
    if unsigned.starts_with("Infinity") {
        return true;
    }
    let bytes = unsigned.as_bytes();
    let mut index = 0usize;
    let mut digits = 0usize;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
        digits += 1;
    }
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
            digits += 1;
        }
    }
    digits > 0
}

pub(crate) fn is_ecma_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

fn is_email(value: &Value) -> bool {
    let Value::String(text) = value else {
        return false;
    };
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.is_empty() || domain.contains('@') {
        return false;
    }
    if local.chars().any(is_ecma_whitespace) || domain.chars().any(is_ecma_whitespace) {
        return false;
    }
    let Some(dot) = domain.find('.') else {
        return false;
    };
    dot > 0 && dot + 1 < domain.len()
}

fn is_url(value: &Value) -> bool {
    let Value::String(text) = value else {
        return false;
    };
    if text.is_empty()
        || text
            .chars()
            .any(|character| is_ecma_whitespace(character) || character.is_control())
    {
        return false;
    }
    let Some((scheme, rest)) = text.split_once(':') else {
        return false;
    };
    if !is_url_scheme(scheme) {
        return false;
    }
    let Some(after_slashes) = rest.strip_prefix("//") else {
        return false;
    };
    let authority_end = after_slashes
        .find(['/', '?', '#'])
        .unwrap_or(after_slashes.len());
    let authority = &after_slashes[..authority_end];
    if authority.is_empty() {
        return false;
    }
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host_port)| host_port);
    if host_port.is_empty() {
        return false;
    }
    if let Some(after_open) = host_port.strip_prefix('[') {
        let Some(close) = after_open.find(']') else {
            return false;
        };
        if close == 0 {
            return false;
        }
        let address = &after_open[..close];
        if !address
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == ':' || character == '.')
        {
            return false;
        }
        let remainder = &after_open[close + 1..];
        return remainder.is_empty() || is_url_port(remainder);
    }
    let (host, port) = match host_port.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host_port, None),
    };
    if host.is_empty() || host.contains(['[', ']', ':', '@']) {
        return false;
    }
    port.is_none_or(|port| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()))
}

fn is_url_scheme(scheme: &str) -> bool {
    let mut characters = scheme.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && characters.all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        })
}

fn is_url_port(suffix: &str) -> bool {
    let Some(port) = suffix.strip_prefix(':') else {
        return false;
    };
    !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())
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
