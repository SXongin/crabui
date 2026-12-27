//! Structural validation for Feishu Card JSON 2.0 documents.

use std::collections::BTreeSet;
use std::fmt;

use serde_json::{Map, Value};

use crate::card::FeishuCard;

const MAX_BODY_ELEMENTS: usize = 200;
const MAX_TABLES: usize = 5;
const MAX_CHARTS: usize = 5;
const MAX_CARD_BYTES: usize = 30_000;
const MAX_ELEMENT_ID_CHARS: usize = 20;
const MAX_VALIDATION_DEPTH: usize = 64;
const ALLOWED_TAGS: [&str; 12] = [
    "markdown",
    "div",
    "hr",
    "column_set",
    "column",
    "table",
    "chart",
    "form",
    "input",
    "select_static",
    "date_picker",
    "button",
];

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
    names: BTreeSet<String>,
    element_ids: BTreeSet<String>,
    allowed_plain_text: BTreeSet<String>,
    tables: usize,
    charts: usize,
    too_deep: bool,
}

impl Validator {
    fn push(&mut self, path: impl Into<String>, rule: &'static str, message: impl Into<String>) {
        self.issues
            .push(ValidationIssue::new(path.into(), rule, message.into()));
    }

    fn mark_too_deep(&mut self, path: &str) {
        if !self.too_deep {
            self.too_deep = true;
            self.push(
                path,
                "depth",
                format!("card nesting exceeds {MAX_VALIDATION_DEPTH} levels"),
            );
        }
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
                    self.validate_text(
                        header.get("title"),
                        "$.header.title",
                        "header.title",
                        "header.title",
                    );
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
                        for (index, element) in elements.iter().enumerate() {
                            let path = index_path("$.body.elements", index);
                            self.walk_element(element, &path, true, false, 0);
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

        self.scan_plain_text(value, "$", 0);

        if self.tables > MAX_TABLES {
            self.push(
                "$",
                "table.count",
                format!("card has {} tables (max {MAX_TABLES})", self.tables),
            );
        }
        if self.charts > MAX_CHARTS {
            self.push(
                "$",
                "chart.count",
                format!("card has {} charts (max {MAX_CHARTS})", self.charts),
            );
        }

        if !self.too_deep {
            if let Ok(bytes) = serde_json::to_vec(value) {
                if bytes.len() > MAX_CARD_BYTES {
                    self.push(
                        "$",
                        "size",
                        format!(
                            "card must be at most {MAX_CARD_BYTES} bytes when compact-serialized (found {} bytes)",
                            bytes.len()
                        ),
                    );
                }
            }
        }
    }

    fn walk_element(
        &mut self,
        value: &Value,
        path: &str,
        top_level: bool,
        in_form: bool,
        depth: usize,
    ) {
        if depth >= MAX_VALIDATION_DEPTH {
            self.mark_too_deep(path);
            return;
        }
        let Some(element) = value.as_object() else {
            self.push(path, "element", "element must be a JSON object");
            return;
        };
        let tag = match element.get("tag") {
            Some(Value::String(tag)) => tag.as_str(),
            _ => {
                self.push(
                    field_path(path, "tag"),
                    "tag",
                    "element tag must be a string",
                );
                return;
            }
        };
        if tag == "plain_text" {
            return;
        }
        if !ALLOWED_TAGS.contains(&tag) {
            self.push(
                field_path(path, "tag"),
                "tag",
                format!("unknown element tag \"{tag}\""),
            );
            return;
        }

        if in_form && matches!(tag, "form" | "table" | "chart") {
            let message = if tag == "form" {
                "form cannot be nested".to_owned()
            } else {
                format!("form cannot contain {tag}")
            };
            self.push(path, "form.nested", message);
        }

        if let Some(element_id) = element.get("element_id") {
            self.validate_element_id(element_id, path);
        }

        let requires_name = matches!(tag, "input" | "select_static" | "date_picker" | "form");
        if requires_name || element.contains_key("name") {
            self.validate_name(element, path);
        }

        match tag {
            "markdown" => {
                if !element.get("content").is_some_and(Value::is_string) {
                    self.push(
                        field_path(path, "content"),
                        "markdown",
                        "markdown.content must be a string",
                    );
                }
            }
            "div" => self.validate_text(
                element.get("text"),
                &field_path(path, "text"),
                "div.text",
                "plain_text",
            ),
            "hr" => {}
            "column_set" => self.validate_column_set(element, path, in_form, depth),
            "column" => self.validate_column_elements(element, path, in_form, depth),
            "table" => self.validate_table(element, path),
            "chart" => self.validate_chart(element, path),
            "form" => self.validate_form(element, path, top_level, in_form, depth),
            "input" => self.validate_control(element, path, "input"),
            "select_static" => {
                self.validate_control(element, path, "select_static");
                if let Some(options) = element.get("options") {
                    let options_path = field_path(path, "options");
                    match options.as_array() {
                        None => self.push(
                            &options_path,
                            "select_static",
                            "select_static.options must be an array",
                        ),
                        Some(options) => {
                            for (index, option) in options.iter().enumerate() {
                                let option_path = index_path(&options_path, index);
                                let Some(option) = option.as_object() else {
                                    self.push(
                                        &option_path,
                                        "select_static",
                                        "select_static option must be a JSON object",
                                    );
                                    continue;
                                };
                                self.validate_text(
                                    option.get("text"),
                                    &field_path(&option_path, "text"),
                                    "option text",
                                    "plain_text",
                                );
                            }
                        }
                    }
                }
            }
            "date_picker" => self.validate_control(element, path, "date_picker"),
            "button" => self.validate_text(
                element.get("text"),
                &field_path(path, "text"),
                "button.text",
                "plain_text",
            ),
            _ => {}
        }
    }

    fn validate_control(&mut self, element: &Map<String, Value>, path: &str, tag: &str) {
        for field in ["label", "placeholder"] {
            if let Some(value) = element.get(field) {
                let field_name = if tag == "input" {
                    format!("input.{field}")
                } else {
                    format!("{tag}.{field}")
                };
                self.validate_text(
                    Some(value),
                    &field_path(path, field),
                    &field_name,
                    "plain_text",
                );
            }
        }
    }

    fn validate_column_set(
        &mut self,
        element: &Map<String, Value>,
        path: &str,
        in_form: bool,
        depth: usize,
    ) {
        let columns_path = field_path(path, "columns");
        let Some(Value::Array(columns)) = element.get("columns") else {
            self.push(
                &columns_path,
                "column_set",
                "column_set.columns must be a non-empty array",
            );
            return;
        };
        if columns.is_empty() {
            self.push(
                &columns_path,
                "column_set",
                "column_set.columns must be a non-empty array",
            );
            return;
        }
        for (index, column) in columns.iter().enumerate() {
            let column_path = index_path(&columns_path, index);
            let Some(column_object) = column.as_object() else {
                self.push(
                    &column_path,
                    "column_set",
                    "column_set column must be a JSON object",
                );
                continue;
            };
            if column_object.get("tag").and_then(Value::as_str) != Some("column") {
                self.push(
                    field_path(&column_path, "tag"),
                    "column_set",
                    "column_set column must have tag \"column\"",
                );
                continue;
            }
            self.walk_element(column, &column_path, false, in_form, depth + 1);
        }
    }

    fn validate_column_elements(
        &mut self,
        element: &Map<String, Value>,
        path: &str,
        in_form: bool,
        depth: usize,
    ) {
        let elements_path = field_path(path, "elements");
        let Some(Value::Array(children)) = element.get("elements") else {
            self.push(&elements_path, "column", "column.elements must be an array");
            return;
        };
        for (index, child) in children.iter().enumerate() {
            let child_path = index_path(&elements_path, index);
            self.walk_element(child, &child_path, false, in_form, depth + 1);
        }
    }

    fn validate_table(&mut self, element: &Map<String, Value>, path: &str) {
        self.tables += 1;
        let columns_path = field_path(path, "columns");
        let mut column_names = Vec::new();
        let mut seen_columns = BTreeSet::new();
        match element.get("columns") {
            Some(Value::Array(columns)) if !columns.is_empty() => {
                for (index, column) in columns.iter().enumerate() {
                    let column_path = index_path(&columns_path, index);
                    let Some(column_object) = column.as_object() else {
                        self.push(
                            &column_path,
                            "table.columns",
                            "table column must be a JSON object",
                        );
                        continue;
                    };
                    match column_object.get("name") {
                        Some(Value::String(name)) if !name.is_empty() => {
                            if seen_columns.insert(name.clone()) {
                                column_names.push(name.clone());
                            } else {
                                self.push(
                                    field_path(&column_path, "name"),
                                    "table.columns",
                                    format!("duplicate table column name \"{name}\""),
                                );
                            }
                        }
                        _ => self.push(
                            field_path(&column_path, "name"),
                            "table.columns",
                            "table column name must be a non-empty string",
                        ),
                    }
                }
            }
            _ => self.push(
                &columns_path,
                "table.columns",
                "table.columns must be a non-empty array",
            ),
        }

        let page_size_ok = element
            .get("page_size")
            .and_then(Value::as_i64)
            .is_some_and(|size| (1..=10).contains(&size));
        if !page_size_ok {
            self.push(
                field_path(path, "page_size"),
                "table.page_size",
                "table.page_size must be an integer in 1..=10",
            );
        }

        let rows_path = field_path(path, "rows");
        match element.get("rows") {
            Some(Value::Array(rows)) => {
                for (index, row) in rows.iter().enumerate() {
                    let row_path = index_path(&rows_path, index);
                    let Some(row_object) = row.as_object() else {
                        self.push(&row_path, "table.row", "table row must be a JSON object");
                        continue;
                    };
                    for column_name in &column_names {
                        if !row_object.contains_key(column_name) {
                            self.push(
                                &row_path,
                                "table.row",
                                format!("table row is missing column \"{column_name}\""),
                            );
                        }
                    }
                    for key in row_object.keys() {
                        if !seen_columns.contains(key) {
                            self.push(
                                &row_path,
                                "table.row",
                                format!("table row has unknown column \"{key}\""),
                            );
                        }
                    }
                }
            }
            _ => self.push(&rows_path, "table.rows", "table.rows must be an array"),
        }
    }

    fn validate_chart(&mut self, element: &Map<String, Value>, path: &str) {
        self.charts += 1;
        let spec_path = field_path(path, "chart_spec");
        match element.get("chart_spec").and_then(Value::as_object) {
            Some(spec) => {
                let chart_type = spec.get("type").and_then(Value::as_str);
                if !matches!(chart_type, Some("bar" | "line" | "area" | "pie")) {
                    self.push(
                        field_path(&spec_path, "type"),
                        "chart.type",
                        "chart_spec.type must be one of \"bar\", \"line\", \"area\", or \"pie\"",
                    );
                }
            }
            None => self.push(
                &spec_path,
                "chart",
                "chart.chart_spec must be a JSON object",
            ),
        }
    }

    fn validate_form(
        &mut self,
        element: &Map<String, Value>,
        path: &str,
        top_level: bool,
        in_form: bool,
        depth: usize,
    ) {
        if !top_level && !in_form {
            self.push(
                path,
                "form.top_level",
                "form must be at the top level of the card",
            );
        }

        let form_id = match element.get("name") {
            Some(Value::String(name)) if !name.is_empty() => match name.strip_prefix("f_") {
                Some(id) if !id.is_empty() => Some(id.to_owned()),
                _ => {
                    self.push(
                        field_path(path, "name"),
                        "form.name",
                        "form name must be \"f_<form_id>\"",
                    );
                    None
                }
            },
            _ => None,
        };

        let elements_path = field_path(path, "elements");
        let Some(Value::Array(elements)) = element.get("elements") else {
            self.push(
                &elements_path,
                "form.elements",
                "form.elements must be an array",
            );
            return;
        };

        let mut button_indices = Vec::new();
        for (index, child) in elements.iter().enumerate() {
            let child_path = index_path(&elements_path, index);
            if let Some(child_object) = child.as_object() {
                match child_object.get("tag").and_then(Value::as_str) {
                    Some("input" | "select_static" | "date_picker") => {}
                    Some("button") => button_indices.push(index),
                    Some("form" | "table" | "chart") => {}
                    Some(tag) => self.push(
                        &child_path,
                        "form.field_tag",
                        format!(
                            "form field children must be input, select_static, date_picker, or the submit button (found \"{tag}\")"
                        ),
                    ),
                    None => {}
                }
            }
            self.walk_element(child, &child_path, false, true, depth + 1);
        }

        if button_indices.len() != 1 {
            self.push(
                path,
                "form.submit",
                format!(
                    "form must have exactly one submit button (found {})",
                    button_indices.len()
                ),
            );
        } else {
            let index = button_indices[0];
            let button_path = index_path(&elements_path, index);
            let Some(button) = elements[index].as_object() else {
                return;
            };
            if let Some(form_id) = form_id.as_deref() {
                if button.get("name").and_then(Value::as_str) != Some(form_id) {
                    self.push(
                        field_path(&button_path, "name"),
                        "form.submit.name",
                        format!("form submit button name must be \"{form_id}\""),
                    );
                }
                let action_id = button
                    .get("value")
                    .and_then(Value::as_object)
                    .and_then(|value| value.get("actionId"))
                    .and_then(Value::as_str);
                if action_id != Some(form_id) {
                    self.push(
                        field_path(&field_path(&button_path, "value"), "actionId"),
                        "form.submit.action",
                        format!("form submit button action id must be \"{form_id}\""),
                    );
                }
            }
            if button.get("form_action_type").and_then(Value::as_str) != Some("submit") {
                self.push(
                    field_path(&button_path, "form_action_type"),
                    "form.submit.action_type",
                    "form submit button form_action_type must be \"submit\"",
                );
            }
        }
    }

    fn validate_text(
        &mut self,
        value: Option<&Value>,
        path: &str,
        field: &str,
        rule: &'static str,
    ) {
        let valid = match value.and_then(Value::as_object) {
            Some(text) if text.get("tag").and_then(Value::as_str) == Some("plain_text") => {
                self.allowed_plain_text.insert(path.to_owned());
                text.get("content").is_some_and(Value::is_string)
            }
            _ => false,
        };
        if !valid {
            self.push(
                path,
                rule,
                format!("{field} must be a plain_text text object"),
            );
        }
    }

    fn validate_name(&mut self, element: &Map<String, Value>, element_path: &str) {
        let path = field_path(element_path, "name");
        match element.get("name") {
            Some(Value::String(name)) if !name.is_empty() => {
                if !self.names.insert(name.clone()) {
                    self.push(
                        &path,
                        "name.duplicate",
                        format!("duplicate name \"{name}\""),
                    );
                }
            }
            _ => self.push(&path, "name", "name must be a non-empty string"),
        }
    }

    fn validate_element_id(&mut self, value: &Value, element_path: &str) {
        let path = field_path(element_path, "element_id");
        let Some(id) = value.as_str() else {
            self.push(&path, "element_id", "element_id must be a non-empty string");
            return;
        };
        if id.is_empty() {
            self.push(&path, "element_id", "element_id must be a non-empty string");
            return;
        }
        if id.chars().count() > MAX_ELEMENT_ID_CHARS {
            self.push(
                &path,
                "element_id.length",
                format!("element_id \"{id}\" must be at most {MAX_ELEMENT_ID_CHARS} characters"),
            );
        }
        if !self.element_ids.insert(id.to_owned()) {
            self.push(
                &path,
                "element_id.duplicate",
                format!("duplicate element_id \"{id}\""),
            );
        }
    }

    fn scan_plain_text(&mut self, value: &Value, path: &str, depth: usize) {
        if depth >= MAX_VALIDATION_DEPTH {
            self.mark_too_deep(path);
            return;
        }
        match value {
            Value::Object(object) => {
                if object.get("tag").and_then(Value::as_str) == Some("plain_text")
                    && !self.allowed_plain_text.contains(path)
                {
                    self.push(
                        path,
                        "plain_text",
                        "plain_text is only allowed in text objects",
                    );
                }
                for (key, child) in object {
                    let child_path = field_path(path, key);
                    self.scan_plain_text(child, &child_path, depth + 1);
                }
            }
            Value::Array(items) => {
                for (index, child) in items.iter().enumerate() {
                    let child_path = index_path(path, index);
                    self.scan_plain_text(child, &child_path, depth + 1);
                }
            }
            _ => {}
        }
    }
}

fn field_path(base: &str, key: &str) -> String {
    if is_identifier_key(key) {
        format!("{base}.{key}")
    } else {
        let quoted = Value::String(key.to_owned()).to_string();
        format!("{base}[{quoted}]")
    }
}

fn is_identifier_key(key: &str) -> bool {
    !key.is_empty()
        && key.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
}

fn index_path(base: &str, index: usize) -> String {
    format!("{base}[{index}]")
}
