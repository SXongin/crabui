//! Pure ECMA-262-compatible value coercion, arithmetic, and formatting.

use crate::value::Value;

use super::evaluated::Node;

pub(super) fn number_value(value: f64) -> Node {
    Node::Value(Value::from_f64(value))
}

pub(super) fn is_truthy(node: &Node) -> bool {
    match node {
        Node::Value(value) => match value {
            Value::Null => false,
            Value::Bool(value) => *value,
            Value::Number(number) => number.as_f64() != 0.0,
            Value::String(value) => !value.is_empty(),
            Value::Array(_) | Value::Object(_) => true,
        },
        Node::Component(_)
        | Node::Binding(_)
        | Node::Action(_)
        | Node::Array(_)
        | Node::Object(_) => true,
    }
}

/// Negates the numeric coercion of `node`, collapsing non-finite results.
pub(super) fn negate(node: &Node) -> Node {
    number_value(-to_number(node))
}

/// Adds two nodes using OpenUI string-join or numeric semantics.
pub(super) fn add(left: &Node, right: &Node) -> Node {
    if is_string_node(left) || is_string_node(right) {
        Node::Value(Value::String(format!(
            "{}{}",
            to_string_coerced(left),
            to_string_coerced(right)
        )))
    } else {
        number_value(to_number(left) + to_number(right))
    }
}

/// Subtracts two nodes numerically.
pub(super) fn subtract(left: &Node, right: &Node) -> Node {
    number_value(to_number(left) - to_number(right))
}

/// Multiplies two nodes numerically.
pub(super) fn multiply(left: &Node, right: &Node) -> Node {
    number_value(to_number(left) * to_number(right))
}

/// Divides two nodes numerically; a zero divisor yields zero.
pub(super) fn divide(left: &Node, right: &Node) -> Node {
    let divisor = to_number(right);
    if divisor == 0.0 {
        number_value(0.0)
    } else {
        number_value(to_number(left) / divisor)
    }
}

/// Computes the numeric remainder; a zero divisor yields zero.
pub(super) fn remainder(left: &Node, right: &Node) -> Node {
    let divisor = to_number(right);
    if divisor == 0.0 {
        number_value(0.0)
    } else {
        number_value(to_number(left) % divisor)
    }
}

/// Loose equality following ECMA-262 IsLooselyEqual.
///
/// Object-like nodes compare structurally because the pure value model has no
/// observable object identity: the same referenced object/array/component and
/// distinct equal literals compare equal. Plain `Value` objects/arrays and
/// mixed `Node::Object`/`Node::Array` representations normalize recursively.
pub(super) fn loose_equal(left: &Node, right: &Node) -> bool {
    match (loose_tag(left), loose_tag(right)) {
        (LooseTag::Null, LooseTag::Null) => true,
        (LooseTag::Null, _) | (_, LooseTag::Null) => false,
        (LooseTag::Bool, LooseTag::Bool) => bool_value(left) == bool_value(right),
        (LooseTag::Number, LooseTag::Number) => number_value_of(left) == number_value_of(right),
        (LooseTag::String, LooseTag::String) => string_value_of(left) == string_value_of(right),
        (LooseTag::Object, LooseTag::Object) => object_like_equal(left, right),
        (LooseTag::Bool, _) => loose_equal(
            &number_value(if bool_value(left) { 1.0 } else { 0.0 }),
            right,
        ),
        (_, LooseTag::Bool) => loose_equal(
            left,
            &number_value(if bool_value(right) { 1.0 } else { 0.0 }),
        ),
        (LooseTag::Number, LooseTag::String) => {
            let Some(parsed) = parse_ecma_number(string_value_of(right)) else {
                return false;
            };
            number_value_of(left) == parsed
        }
        (LooseTag::String, LooseTag::Number) => {
            let Some(parsed) = parse_ecma_number(string_value_of(left)) else {
                return false;
            };
            parsed == number_value_of(right)
        }
        (LooseTag::Object, LooseTag::Number | LooseTag::String) => {
            loose_equal(&Node::Value(Value::String(to_string_coerced(left))), right)
        }
        (LooseTag::Number | LooseTag::String, LooseTag::Object) => {
            loose_equal(left, &Node::Value(Value::String(to_string_coerced(right))))
        }
    }
}

fn object_like_equal(left: &Node, right: &Node) -> bool {
    match (left, right) {
        (Node::Value(left), Node::Value(right)) => left == right,
        (Node::Value(value), node) => value_matches_node(value, node),
        (node, Node::Value(value)) => value_matches_node(value, node),
        (Node::Array(left), Node::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| object_like_equal(left, right))
        }
        (Node::Object(left), Node::Object(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|((left_key, left), (right_key, right))| {
                        left_key == right_key && object_like_equal(left, right)
                    })
        }
        (Node::Component(left), Node::Component(right)) => left == right,
        (Node::Binding(left), Node::Binding(right)) => left == right,
        (Node::Action(left), Node::Action(right)) => left == right,
        _ => false,
    }
}

fn value_matches_node(value: &Value, node: &Node) -> bool {
    match (value, node) {
        (_, Node::Value(node_value)) => value == node_value,
        (Value::Array(values), Node::Array(items)) => {
            values.len() == items.len()
                && values
                    .iter()
                    .zip(items)
                    .all(|(value, item)| value_matches_node(value, item))
        }
        (Value::Object(map), Node::Object(entries)) => {
            map.len() == entries.len()
                && map
                    .iter()
                    .zip(entries)
                    .all(|((key, value), (entry_key, entry))| {
                        key == entry_key && value_matches_node(value, entry)
                    })
        }
        _ => false,
    }
}

/// Compares two nodes numerically (`>`).
pub(super) fn greater(left: &Node, right: &Node) -> bool {
    to_number(left) > to_number(right)
}

/// Compares two nodes numerically (`<`).
pub(super) fn less(left: &Node, right: &Node) -> bool {
    to_number(left) < to_number(right)
}

/// Compares two nodes numerically (`>=`).
pub(super) fn greater_equal(left: &Node, right: &Node) -> bool {
    to_number(left) >= to_number(right)
}

/// Compares two nodes numerically (`<=`).
pub(super) fn less_equal(left: &Node, right: &Node) -> bool {
    to_number(left) <= to_number(right)
}

/// Coerces a node to a string following the evaluator's value model.
pub(super) fn to_string_coerced(node: &Node) -> String {
    match node {
        Node::Value(value) => value_to_coerced_string(value),
        Node::Array(items) => items
            .iter()
            .map(null_as_empty_string)
            .collect::<Vec<_>>()
            .join(","),
        Node::Object(_) | Node::Component(_) | Node::Binding(_) | Node::Action(_) => {
            "[object Object]".to_owned()
        }
    }
}

fn null_as_empty_string(node: &Node) -> String {
    match node {
        Node::Value(Value::Null) => String::new(),
        other => to_string_coerced(other),
    }
}

fn value_to_coerced_string(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(value) => {
            if *value {
                "true".to_owned()
            } else {
                "false".to_owned()
            }
        }
        Value::Number(number) => number_to_string(number.as_f64()),
        Value::String(value) => value.clone(),
        Value::Array(items) => items
            .iter()
            .map(|value| match value {
                Value::Null => String::new(),
                other => value_to_coerced_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn is_string_node(node: &Node) -> bool {
    matches!(node, Node::Value(Value::String(_)))
}

fn loose_tag(node: &Node) -> LooseTag {
    match node {
        Node::Value(Value::Null) => LooseTag::Null,
        Node::Value(Value::Bool(_)) => LooseTag::Bool,
        Node::Value(Value::Number(_)) => LooseTag::Number,
        Node::Value(Value::String(_)) => LooseTag::String,
        Node::Value(Value::Array(_))
        | Node::Value(Value::Object(_))
        | Node::Array(_)
        | Node::Object(_)
        | Node::Component(_)
        | Node::Binding(_)
        | Node::Action(_) => LooseTag::Object,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LooseTag {
    Null,
    Bool,
    Number,
    String,
    Object,
}

fn bool_value(node: &Node) -> bool {
    match node {
        Node::Value(Value::Bool(value)) => *value,
        _ => false,
    }
}

fn number_value_of(node: &Node) -> f64 {
    match node {
        Node::Value(Value::Number(number)) => number.as_f64(),
        _ => 0.0,
    }
}

fn string_value_of(node: &Node) -> &str {
    match node {
        Node::Value(Value::String(value)) => value.as_str(),
        _ => "",
    }
}

/// Coerces a node to `f64` using the OpenUI `toNumber` rules.
pub(super) fn to_number(node: &Node) -> f64 {
    match node {
        Node::Value(value) => match value {
            Value::Null => 0.0,
            Value::Bool(value) => {
                if *value {
                    1.0
                } else {
                    0.0
                }
            }
            Value::Number(number) => number.as_f64(),
            Value::String(value) => parse_ecma_number(value).unwrap_or(0.0),
            Value::Array(_) | Value::Object(_) => 0.0,
        },
        Node::Array(_)
        | Node::Object(_)
        | Node::Component(_)
        | Node::Binding(_)
        | Node::Action(_) => 0.0,
    }
}

/// Formats a finite number using ECMA-262 `Number::toString` (radix 10).
pub(super) fn number_to_string(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-Infinity".to_owned()
        } else {
            "Infinity".to_owned()
        };
    }
    let negative = value < 0.0;
    let absolute = if negative { -value } else { value };
    let scientific = format!("{absolute:e}");
    let (mantissa, exponent) = match scientific.split_once('e') {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().unwrap_or(0)),
        None => (scientific.as_str(), 0),
    };
    let digits: String = mantissa
        .chars()
        .filter(|character| *character != '.')
        .collect();
    if digits.is_empty() {
        return "0".to_owned();
    }
    let digit_count = digits.len() as i32;
    let n = exponent + 1;
    let formatted = if digit_count <= n && n <= 21 {
        let zeros = usize::try_from(n - digit_count).unwrap_or(0);
        format!("{digits}{}", "0".repeat(zeros))
    } else if 0 < n && n <= 21 {
        let split = usize::try_from(n).unwrap_or(0).min(digits.len());
        format!("{}.{}", &digits[..split], &digits[split..])
    } else if -6 < n && n <= 0 {
        let zeros = usize::try_from(-n).unwrap_or(0);
        format!("0.{}{}", "0".repeat(zeros), digits)
    } else {
        let exponent = n - 1;
        let sign = if exponent >= 0 { '+' } else { '-' };
        let magnitude = exponent.unsigned_abs();
        if digits.len() == 1 {
            format!("{digits}e{sign}{magnitude}")
        } else {
            format!("{}.{}e{sign}{magnitude}", &digits[..1], &digits[1..])
        }
    };
    if negative {
        format!("-{formatted}")
    } else {
        formatted
    }
}

/// Parses an ECMAScript `StringNumericLiteral` into a number.
///
/// Returns `None` for strings that are not numeric literals; callers decide
/// whether `None` becomes zero or fails equality.
pub(super) fn parse_ecma_number(text: &str) -> Option<f64> {
    let trimmed = text.trim_matches(crate::validation::is_ecma_whitespace);
    if trimmed.is_empty() {
        return Some(0.0);
    }
    let bytes = trimmed.as_bytes();
    let (has_sign, negative, body) = match bytes[0] {
        b'+' => (true, false, &trimmed[1..]),
        b'-' => (true, true, &trimmed[1..]),
        _ => (false, false, trimmed),
    };
    if body == "Infinity" {
        return Some(if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    if !has_sign {
        if let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
            return parse_radix(hex, 16.0);
        }
        if let Some(binary) = body.strip_prefix("0b").or_else(|| body.strip_prefix("0B")) {
            return parse_radix(binary, 2.0);
        }
        if let Some(octal) = body.strip_prefix("0o").or_else(|| body.strip_prefix("0O")) {
            return parse_radix(octal, 8.0);
        }
    }
    let body_bytes = body.as_bytes();
    let mut index = 0usize;
    let mut digits = 0usize;
    while index < body_bytes.len() && body_bytes[index].is_ascii_digit() {
        index += 1;
        digits += 1;
    }
    if index < body_bytes.len() && body_bytes[index] == b'.' {
        index += 1;
        while index < body_bytes.len() && body_bytes[index].is_ascii_digit() {
            index += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if index < body_bytes.len() && (body_bytes[index] == b'e' || body_bytes[index] == b'E') {
        index += 1;
        if index < body_bytes.len() && (body_bytes[index] == b'+' || body_bytes[index] == b'-') {
            index += 1;
        }
        let exponent_start = index;
        while index < body_bytes.len() && body_bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index == exponent_start {
            return None;
        }
    }
    if index != body_bytes.len() {
        return None;
    }
    let value = body.parse::<f64>().ok()?;
    Some(if negative { -value } else { value })
}

fn parse_radix(body: &str, radix: f64) -> Option<f64> {
    if body.is_empty() {
        return None;
    }
    let radix_digit_limit = radix as u8;
    let mut value = 0.0;
    for byte in body.bytes() {
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => return None,
        };
        if digit >= radix_digit_limit {
            return None;
        }
        value = value * radix + f64::from(digit);
    }
    Some(value)
}

pub(super) fn null_value() -> Node {
    Node::Value(Value::Null)
}

/// Evaluates member access (`object.field`), including array plucking and
/// `.length`.
pub(super) fn member(node: &Node, field: &str) -> Node {
    match node {
        Node::Array(items) => {
            if field == "length" {
                number_value(items.len() as f64)
            } else {
                Node::Array(
                    items
                        .iter()
                        .map(|item| property_lookup(item, field))
                        .collect(),
                )
            }
        }
        Node::Value(Value::Array(items)) => {
            if field == "length" {
                number_value(items.len() as f64)
            } else {
                Node::Array(
                    items
                        .iter()
                        .map(|value| property_lookup(&Node::Value(value.clone()), field))
                        .collect(),
                )
            }
        }
        _ => property_lookup(node, field),
    }
}

/// Evaluates indexing (`object[index]`) on arrays by number and objects by
/// string key.
pub(super) fn index(node: &Node, index_node: &Node) -> Node {
    if is_null_node(node) || is_null_node(index_node) {
        return null_value();
    }
    match node {
        Node::Array(items) => {
            let Some(number) = array_index_number(index_node) else {
                return null_value();
            };
            items.get(number).cloned().unwrap_or_else(null_value)
        }
        Node::Value(Value::Array(items)) => {
            let Some(number) = array_index_number(index_node) else {
                return null_value();
            };
            items
                .get(number)
                .cloned()
                .map_or_else(null_value, Node::Value)
        }
        Node::Object(entries) => {
            let key = to_string_coerced(index_node);
            entries
                .iter()
                .find(|(entry_key, _)| *entry_key == key)
                .map_or_else(null_value, |(_, value)| value.clone())
        }
        Node::Value(Value::Object(object)) => {
            let key = to_string_coerced(index_node);
            object
                .get(&key)
                .cloned()
                .map_or_else(null_value, Node::Value)
        }
        _ => null_value(),
    }
}

fn property_lookup(node: &Node, field: &str) -> Node {
    match node {
        Node::Value(Value::Object(object)) => object
            .get(field)
            .cloned()
            .map_or_else(null_value, Node::Value),
        Node::Object(entries) => entries
            .iter()
            .find(|(key, _)| key == field)
            .map_or_else(null_value, |(_, value)| value.clone()),
        Node::Value(Value::Array(items)) => {
            if field == "length" {
                number_value(items.len() as f64)
            } else if let Some(index) = parse_array_index_field(field) {
                items
                    .get(index)
                    .cloned()
                    .map_or_else(null_value, Node::Value)
            } else {
                null_value()
            }
        }
        Node::Array(items) => {
            if field == "length" {
                number_value(items.len() as f64)
            } else if let Some(index) = parse_array_index_field(field) {
                items.get(index).cloned().unwrap_or_else(null_value)
            } else {
                null_value()
            }
        }
        _ => null_value(),
    }
}

fn is_null_node(node: &Node) -> bool {
    matches!(node, Node::Value(Value::Null))
}

fn array_index_number(node: &Node) -> Option<usize> {
    let value = to_number(node);
    if !value.is_finite() || value < 0.0 || value.fract() != 0.0 {
        return None;
    }
    let max = usize::MAX as f64;
    if value > max {
        return None;
    }
    Some(value as usize)
}

fn parse_array_index_field(field: &str) -> Option<usize> {
    if field.is_empty() || !field.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if field.len() > 1 && field.starts_with('0') {
        return None;
    }
    field.parse::<usize>().ok()
}

/// Extracts owned node elements when `node` is an array value.
pub(super) fn array_items(node: &Node) -> Option<Vec<Node>> {
    match node {
        Node::Array(items) => Some(items.clone()),
        Node::Value(Value::Array(items)) => Some(items.iter().cloned().map(Node::Value).collect()),
        _ => None,
    }
}

/// Resolves a dot-path field argument against a value node.
pub(super) fn get_path(node: &Node, field: &str) -> Node {
    if field.is_empty() {
        return node.clone();
    }
    let mut current = node.clone();
    for segment in field.split('.') {
        current = property_lookup(&current, segment);
    }
    current
}

/// Returns the numeric key for `@Sort` when the node is a number or a
/// numeric string.
pub(super) fn sort_numeric(node: &Node) -> Option<f64> {
    match node {
        Node::Value(Value::Number(number)) => Some(number.as_f64()),
        Node::Value(Value::String(value)) if !value.is_empty() => parse_ecma_number(value),
        _ => None,
    }
}
