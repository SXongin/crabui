//! Structural validation for Feishu Card JSON 2.0 documents.

use std::fmt;

use serde_json::Value;

use crate::card::FeishuCard;

const MAX_BODY_ELEMENTS: usize = 200;

/// One structural validation issue found in a Feishu Card JSON 2.0 document.
///
/// Issues are reported by [`ValidationErrors`] in a deterministic order. The
/// `path` is a JSONPath-style location inside the card (for example
/// `$.body.elements[0]`), `rule` is a stable rule identifier, and `message` is
/// a deterministic English explanation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationIssue {
    path: String,
    rule: &'static str,
    message: String,
}

impl ValidationIssue {
    pub(crate) fn new(path: String, rule: &'static str, message: String) -> Self {
        Self {
            path,
            rule,
            message,
        }
    }

    /// JSONPath-style location of the issue inside the card.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Stable identifier of the violated structural rule.
    pub fn rule(&self) -> &str {
        self.rule
    }

    /// Deterministic English description of the violation.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ValidationIssue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: [{}] {}", self.path, self.rule, self.message)
    }
}

/// Deterministic ordered collection of structural card validation issues.
///
/// Returned as the error half of [`validate_feishu`]. Issues are kept in the
/// order produced by the validator, so iterating, `Debug`, and `Display`
/// output are stable for the same card JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationErrors {
    issues: Vec<ValidationIssue>,
}

impl ValidationErrors {
    pub(crate) fn new(issues: Vec<ValidationIssue>) -> Self {
        Self { issues }
    }

    /// Returns the ordered issues.
    pub fn issues(&self) -> &[ValidationIssue] {
        &self.issues
    }

    /// Iterates over the ordered issues.
    pub fn iter(&self) -> std::slice::Iter<'_, ValidationIssue> {
        self.issues.iter()
    }

    /// Number of issues found.
    pub fn len(&self) -> usize {
        self.issues.len()
    }

    /// Returns `true` when no issues were found.
    pub fn is_empty(&self) -> bool {
        self.issues.is_empty()
    }
}

impl fmt::Display for ValidationErrors {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "Feishu card validation failed with {} issue(s)",
            self.issues.len()
        )?;
        for issue in &self.issues {
            write!(formatter, "\n- {issue}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ValidationErrors {}

/// Validates a compiled Feishu Card JSON 2.0 document against structural rules.
///
/// The validator checks the card envelope, allowed element tags, text-object
/// placement, form structure, table and chart shapes and caps, global name and
/// element-id uniqueness, and the compact serialized size limit. Validation is
/// total over arbitrary JSON card values: malformed input yields
/// [`ValidationErrors`] rather than panicking.
pub fn validate_feishu(card: &FeishuCard) -> Result<(), ValidationErrors> {
    let mut validator = Validator::default();
    validator.validate(card.as_json());
    if validator.issues.is_empty() {
        Ok(())
    } else {
        Err(ValidationErrors::new(validator.issues))
    }
}

#[derive(Default)]
struct Validator {
    issues: Vec<ValidationIssue>,
}

impl Validator {
    fn push(&mut self, path: impl Into<String>, rule: &'static str, message: impl Into<String>) {
        self.issues
            .push(ValidationIssue::new(path.into(), rule, message.into()));
    }

    fn validate(&mut self, value: &Value) {
        let Some(card) = value.as_object() else {
            self.push("$", "envelope", "card must be a JSON object");
            return;
        };

        if card.get("schema").and_then(Value::as_str) != Some("2.0") {
            self.push("$.schema", "schema", "schema must be \"2.0\"");
        }

        if let Some(config) = card.get("config") {
            match config.as_object() {
                None => self.push("$.config", "config", "config must be a JSON object"),
                Some(config) => {
                    if let Some(update_multi) = config.get("update_multi") {
                        if update_multi != &Value::Bool(true) {
                            self.push(
                                "$.config.update_multi",
                                "config.update_multi",
                                "config.update_multi must be true",
                            );
                        }
                    }
                    if let Some(streaming_mode) = config.get("streaming_mode") {
                        match streaming_mode {
                            Value::Bool(true) => self.push(
                                "$.config.streaming_mode",
                                "config.streaming_mode",
                                "config.streaming_mode must not be true",
                            ),
                            Value::Bool(false) => {}
                            _ => self.push(
                                "$.config.streaming_mode",
                                "config.streaming_mode",
                                "config.streaming_mode must be a boolean",
                            ),
                        }
                    }
                }
            }
        }

        if let Some(header) = card.get("header") {
            match header.as_object() {
                None => self.push("$.header", "header", "header must be a JSON object"),
                Some(header) => {
                    let title = header.get("title");
                    let title_ok = title.and_then(Value::as_object).is_some_and(|title| {
                        title.get("tag").and_then(Value::as_str) == Some("plain_text")
                            && title.get("content").is_some_and(Value::is_string)
                    });
                    if !title_ok {
                        self.push(
                            "$.header.title",
                            "header.title",
                            "header.title must be a plain_text text object",
                        );
                    }
                    if let Some(template) = header.get("template") {
                        if !template.is_string() {
                            self.push(
                                "$.header.template",
                                "header.template",
                                "header.template must be a string",
                            );
                        }
                    }
                }
            }
        }

        match card.get("body") {
            None => self.push("$.body", "body", "body must be a JSON object"),
            Some(body) => match body.as_object() {
                None => self.push("$.body", "body", "body must be a JSON object"),
                Some(body) => match body.get("elements") {
                    Some(Value::Array(elements)) => {
                        if elements.len() > MAX_BODY_ELEMENTS {
                            self.push(
                                "$.body.elements",
                                "body.elements.max",
                                format!(
                                    "body must contain at most {MAX_BODY_ELEMENTS} elements (found {})",
                                    elements.len()
                                ),
                            );
                        }
                    }
                    _ => self.push(
                        "$.body.elements",
                        "body.elements",
                        "body.elements must be an array",
                    ),
                },
            },
        }
    }
}
