//! Strict decoding of Feishu `card.action.trigger` callbacks.

use std::fmt;

use crabui::{FormSpec, InstancePath, Number, Object, Value};
use serde_json::{Map, Value as JsonValue};

use crate::Interaction;

/// Deterministic error returned when a Feishu callback payload cannot be
/// decoded into an [`Interaction`].
///
/// Each error carries a stable string code and a deterministic English
/// message. Use [`CallbackError::code`] for programmatic matching and
/// [`CallbackError::message`] or [`Display`](fmt::Display) for diagnostics.
#[derive(Clone, PartialEq, Eq)]
pub struct CallbackError {
    code: &'static str,
    message: String,
}

impl CallbackError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Stable error code identifying the decoding failure.
    pub fn code(&self) -> &str {
        self.code
    }

    /// Deterministic English error message.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for CallbackError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl fmt::Debug for CallbackError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CallbackError")
            .field("code", &self.code)
            .field("message", &self.message)
            .finish()
    }
}

impl std::error::Error for CallbackError {}

/// Decodes a Feishu `card.action.trigger` callback into an [`Interaction`].
///
/// Accepts a full callback envelope, `{event: {action}}`, or top-level
/// `{action}`, preferring `event.action` when both are present and tolerating
/// unknown extra fields.
///
/// Button callbacks decode their action id from `action.value` (a string or an
/// object with `actionId`). Standalone select callbacks carry `action.option`
/// as the value, and standalone input callbacks carry `action.input_value`,
/// applying the reference number syntax when `action.value.kind == "number"`
/// and retaining the raw string for unparseable or non-finite values.
///
/// Form submits (`action.form_value` as an object) take their form id from
/// `action.value.actionId`, falling back to `action.name`. Patch keys remain
/// field names without `$`; when a [`FormSpec`] matches the form instance path
/// the patch is filtered to declared fields and numeric field strings are
/// coerced, while otherwise field-name keys pass through without coercion.
/// Values are converted through checked finite conversion.
///
/// Malformed payloads return a deterministic [`CallbackError`].
pub fn decode_card_action(
    payload: &serde_json::Value,
    forms: &[FormSpec],
) -> Result<Interaction, CallbackError> {
    let action = action_object(payload)?;
    let has_form = action.contains_key("form_value");
    let has_input = action.contains_key("input_value");
    let has_option = action.contains_key("option");
    let marker_count = usize::from(has_form) + usize::from(has_input) + usize::from(has_option);
    if marker_count > 1 {
        return Err(unrecognized_action());
    }
    if has_form {
        return decode_form(action, forms);
    }
    if has_input {
        return decode_input(action);
    }
    if has_option {
        return decode_select(action);
    }
    decode_button(action)
}

fn decode_form(
    action: &Map<String, JsonValue>,
    forms: &[FormSpec],
) -> Result<Interaction, CallbackError> {
    let form_value = action
        .get("form_value")
        .and_then(JsonValue::as_object)
        .ok_or_else(|| {
            CallbackError::new("invalid-form-value", "form_value must be a JSON object")
        })?;
    let form_id = form_action_id(action)?;
    let path = parse_form_path(&form_id)?;
    let matching = forms.iter().find(|form| form.instance_path() == &path);
    let mut patch = Object::new();
    match matching {
        Some(form) => {
            for (key, raw_value) in form_value {
                let Some(field) = form.field(key) else {
                    continue;
                };
                let value = if field.kind() == "number" {
                    match raw_value {
                        JsonValue::String(text) => match parse_number(text) {
                            Some(number) => Value::Number(number),
                            None => continue,
                        },
                        _ => checked_value(raw_value, Some(key))?,
                    }
                } else {
                    checked_value(raw_value, Some(key))?
                };
                patch.insert(key.clone(), value);
            }
        }
        None => {
            for (key, raw_value) in form_value {
                let value = checked_value(raw_value, Some(key))?;
                patch.insert(key.clone(), value);
            }
        }
    }
    Ok(Interaction {
        action_id: Some(form_id),
        value: None,
        patch: Some(patch),
    })
}

fn form_action_id(action: &Map<String, JsonValue>) -> Result<String, CallbackError> {
    if let Some(action_id) = action_id_from_value(action)? {
        return Ok(action_id);
    }
    match action.get("name") {
        None => Err(CallbackError::new(
            "missing-form-id",
            "form submit callback is missing a form id",
        )),
        Some(JsonValue::String(name)) => Ok(name.clone()),
        Some(_) => Err(CallbackError::new(
            "invalid-form-id",
            "form submit callback form id must be a string",
        )),
    }
}

fn parse_form_path(form_id: &str) -> Result<InstancePath, CallbackError> {
    form_id.parse::<InstancePath>().map_err(|_| {
        CallbackError::new(
            "invalid-form-id",
            format!("form submit callback id \"{form_id}\" is not a valid instance path"),
        )
    })
}

fn decode_select(action: &Map<String, JsonValue>) -> Result<Interaction, CallbackError> {
    let action_id = require_action_id(action)?;
    parse_instance_path(&action_id)?;
    let option = action
        .get("option")
        .expect("select marker guarantees option");
    let value = checked_value(option, None)?;
    Ok(Interaction {
        action_id: Some(action_id),
        value: Some(value),
        patch: None,
    })
}

fn decode_input(action: &Map<String, JsonValue>) -> Result<Interaction, CallbackError> {
    let action_id = require_action_id(action)?;
    parse_instance_path(&action_id)?;
    let raw = action
        .get("input_value")
        .expect("input marker guarantees input_value");
    let numeric = action
        .get("value")
        .and_then(JsonValue::as_object)
        .and_then(|value| value.get("kind"))
        .and_then(JsonValue::as_str)
        == Some("number");
    let value = match raw {
        JsonValue::String(text) if numeric => match parse_number(text) {
            Some(number) => Value::Number(number),
            None => Value::String(text.clone()),
        },
        _ => checked_value(raw, None)?,
    };
    Ok(Interaction {
        action_id: Some(action_id),
        value: Some(value),
        patch: None,
    })
}

fn checked_value(raw: &JsonValue, field: Option<&str>) -> Result<Value, CallbackError> {
    Value::try_from(raw).map_err(|error| match field {
        Some(field) => CallbackError::new(
            "invalid-value",
            format!("callback field \"{field}\" value cannot be represented: {error}"),
        ),
        None => CallbackError::new(
            "invalid-value",
            format!("callback value cannot be represented: {error}"),
        ),
    })
}

/// Parses the reference number syntax: trimmed; optional leading `+` or `-`;
/// plain digits, decimal digits, or a leading-dot decimal; optional comma
/// thousands groups; no exponent. Non-finite overflow is treated as
/// unparseable.
fn parse_number(raw: &str) -> Option<Number> {
    let trimmed = raw.trim();
    let (negative, unsigned) = if let Some(rest) = trimmed.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (false, rest)
    } else {
        (false, trimmed)
    };
    if unsigned.is_empty() {
        return None;
    }
    let (integer_part, fraction_part) = match unsigned.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (unsigned, None),
    };
    if let Some(fraction) = fraction_part {
        if fraction.is_empty() || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
    }
    if integer_part.is_empty() {
        fraction_part?;
    } else if !valid_number_integer(integer_part) {
        return None;
    }
    let mut cleaned = String::with_capacity(trimmed.len() + 1);
    if negative {
        cleaned.push('-');
    }
    let integer_digits = integer_part.replace(',', "");
    if integer_digits.is_empty() {
        cleaned.push('0');
    } else {
        cleaned.push_str(&integer_digits);
    }
    if let Some(fraction) = fraction_part {
        cleaned.push('.');
        cleaned.push_str(fraction);
    }
    let value = cleaned.parse::<f64>().ok()?;
    Number::new(value)
}

fn valid_number_integer(part: &str) -> bool {
    if !part.contains(',') {
        return part.bytes().all(|byte| byte.is_ascii_digit());
    }
    let mut groups = part.split(',');
    let first = groups.next().unwrap_or_default();
    if first.is_empty() || first.len() > 3 || !first.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    groups.all(|group| group.len() == 3 && group.bytes().all(|byte| byte.is_ascii_digit()))
}

fn decode_button(action: &Map<String, JsonValue>) -> Result<Interaction, CallbackError> {
    if !action.contains_key("value") {
        return Err(unrecognized_action());
    }
    let action_id = require_action_id(action)?;
    parse_instance_path(&action_id)?;
    Ok(Interaction {
        action_id: Some(action_id),
        value: None,
        patch: None,
    })
}

fn action_object(payload: &serde_json::Value) -> Result<&Map<String, JsonValue>, CallbackError> {
    let object = payload.as_object().ok_or_else(|| {
        CallbackError::new(
            "payload-not-object",
            "callback payload must be a JSON object",
        )
    })?;
    let action = match object.get("event") {
        Some(JsonValue::Object(event)) => match event.get("action") {
            Some(action) => Some(action),
            None => object.get("action"),
        },
        _ => object.get("action"),
    };
    match action {
        None => Err(CallbackError::new(
            "missing-action",
            "callback payload is missing an action object",
        )),
        Some(value) => value.as_object().ok_or_else(|| {
            CallbackError::new("invalid-action", "callback action must be a JSON object")
        }),
    }
}

fn action_id_from_value(action: &Map<String, JsonValue>) -> Result<Option<String>, CallbackError> {
    match action.get("value") {
        None => Ok(None),
        Some(JsonValue::String(action_id)) => Ok(Some(action_id.clone())),
        Some(JsonValue::Object(value)) => match value.get("actionId") {
            None => Ok(None),
            Some(JsonValue::String(action_id)) => Ok(Some(action_id.clone())),
            Some(_) => Err(CallbackError::new(
                "non-string-action-id",
                "callback actionId must be a string",
            )),
        },
        Some(_) => Err(unrecognized_action()),
    }
}

fn require_action_id(action: &Map<String, JsonValue>) -> Result<String, CallbackError> {
    action_id_from_value(action)?.ok_or_else(|| {
        CallbackError::new(
            "missing-action-id",
            "callback action is missing an actionId",
        )
    })
}

fn parse_instance_path(action_id: &str) -> Result<InstancePath, CallbackError> {
    action_id.parse::<InstancePath>().map_err(|_| {
        CallbackError::new(
            "invalid-action-id",
            format!("callback actionId \"{action_id}\" is not a valid instance path"),
        )
    })
}

fn unrecognized_action() -> CallbackError {
    CallbackError::new(
        "unrecognized-action",
        "callback action does not match a supported button, select, input, or form shape",
    )
}
