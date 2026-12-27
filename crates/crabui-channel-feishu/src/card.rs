//! Opaque compiled Feishu Card JSON 2.0 document wrapper.

use serde::Serialize;
use serde_json::Value;

const MAX_FALLBACK_CHARS: usize = 200;
const MAX_FALLBACK_DEPTH: usize = 64;

/// An opaque compiled Feishu Card JSON 2.0 document.
///
/// The card can be serialized directly with serde, inspected as
/// [`serde_json::Value`] through [`FeishuCard::as_json`] or converted with
/// [`FeishuCard::into_json`], and exposes its sanitized notification text
/// through [`FeishuCard::fallback_text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeishuCard {
    json: Value,
    fallback_text: String,
}

impl FeishuCard {
    pub(crate) fn new(json: Value, fallback_text: String) -> Self {
        Self {
            json,
            fallback_text,
        }
    }

    /// Builds a card wrapper from an arbitrary JSON value.
    ///
    /// This supports hosts and tests that need to run the structural gate
    /// [`validate_feishu`](crate::validate_feishu) over card JSON obtained
    /// outside the channel renderer. The fallback notification text is
    /// derived from the value with the same sanitization rules used for
    /// rendered cards.
    pub fn from_json(json: Value) -> Self {
        let fallback_text = fallback_text_from_json(&json);
        Self {
            json,
            fallback_text,
        }
    }

    /// Returns the compiled card as a borrowed JSON value.
    pub fn as_json(&self) -> &serde_json::Value {
        &self.json
    }

    /// Consumes the card and returns the owned JSON value.
    pub fn into_json(self) -> serde_json::Value {
        self.json
    }

    /// Sanitized fallback notification text for this card.
    ///
    /// The text derives from the card header or first rendered text element,
    /// collapses whitespace and markdown markers, trims, truncates to 200
    /// characters, and falls back to the neutral `…` placeholder.
    pub fn fallback_text(&self) -> &str {
        &self.fallback_text
    }
}

impl Serialize for FeishuCard {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.json.serialize(serializer)
    }
}

pub(crate) fn fallback_text_from_json(value: &Value) -> String {
    let header = value
        .get("header")
        .and_then(|header| header.get("title"))
        .and_then(|title| title.get("content"))
        .and_then(Value::as_str)
        .filter(|header| !header.is_empty())
        .map(str::to_owned);
    let raw = header
        .or_else(|| {
            let elements = value
                .get("body")
                .and_then(|body| body.get("elements"))
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let text = first_text(elements, 0);
            (!text.is_empty()).then_some(text)
        })
        .unwrap_or_default();
    let sanitized = sanitize_fallback(&raw);
    let truncated = sanitized
        .chars()
        .take(MAX_FALLBACK_CHARS)
        .collect::<String>();
    if truncated.is_empty() {
        "…".to_owned()
    } else {
        truncated
    }
}

fn first_text(elements: &[Value], depth: usize) -> String {
    if depth >= MAX_FALLBACK_DEPTH {
        return String::new();
    }
    for element in elements {
        let tag = element.get("tag").and_then(Value::as_str).unwrap_or("");
        if tag == "markdown" {
            return element
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
        }
        if tag == "div" {
            return element
                .get("text")
                .and_then(|text| text.get("content"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
        }
        if tag == "column_set" {
            if let Some(columns) = element.get("columns").and_then(Value::as_array) {
                for column in columns {
                    if let Some(nested) = column.get("elements").and_then(Value::as_array) {
                        let nested_text = first_text(nested, depth + 1);
                        if !nested_text.is_empty() {
                            return nested_text;
                        }
                    }
                }
            }
        }
    }
    String::new()
}

fn sanitize_fallback(raw: &str) -> String {
    let mut sanitized = String::new();
    let mut pending_space = false;
    for character in raw.chars() {
        if matches!(character, '#' | '>' | '-' | '*') || character.is_whitespace() {
            if !sanitized.is_empty() {
                pending_space = true;
            }
        } else {
            if pending_space {
                sanitized.push(' ');
                pending_space = false;
            }
            sanitized.push(character);
        }
    }
    sanitized.trim().to_owned()
}
