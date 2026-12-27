//! Opaque compiled Feishu Card JSON 2.0 document wrapper.

use serde::Serialize;

/// An opaque compiled Feishu Card JSON 2.0 document.
///
/// The card can be serialized directly with serde, inspected as
/// [`serde_json::Value`] through [`FeishuCard::as_json`] or converted with
/// [`FeishuCard::into_json`], and exposes its sanitized notification text
/// through [`FeishuCard::fallback_text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeishuCard {
    json: serde_json::Value,
    fallback_text: String,
}

impl FeishuCard {
    pub(crate) fn new(json: serde_json::Value, fallback_text: String) -> Self {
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
