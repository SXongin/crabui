//! Runtime snapshot to Feishu Card JSON 2.0 renderer.

use std::collections::BTreeMap;

use crabui::diagnostics::codes;
use crabui::{
    ComponentInstance, Diagnostic, DiagnosticSource, InstancePath, Node, Number, RuntimeSnapshot,
    Value as CoreValue,
};
use serde_json::{Map, Value, json};

use crate::card::FeishuCard;

pub(crate) struct Rendered {
    pub(crate) card: FeishuCard,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

enum Item {
    Header(String),
    Element(Value),
}

/// Renders one runtime snapshot into a Feishu Card JSON 2.0 document.
pub(crate) fn render_snapshot(snapshot: &RuntimeSnapshot) -> Rendered {
    let mut renderer = Renderer {
        snapshot,
        element_ids: BTreeMap::new(),
    };
    let mut items = Vec::new();
    if let Some(root) = snapshot.evaluated_tree().root() {
        renderer.walk_node(root, &mut items);
    }

    let mut header: Option<String> = None;
    let mut body = Vec::new();
    for item in items {
        match item {
            Item::Header(text) => {
                if header.is_none() {
                    header = Some(text);
                }
            }
            Item::Element(element) => body.push(element),
        }
    }
    if body.len() > MAX_BODY_ELEMENTS {
        body.truncate(MAX_BODY_ELEMENTS);
    }
    if body.is_empty() {
        body.push(md("…"));
    }
    if let Some(name) = find_name_collision(&body) {
        let json = object(vec![
            ("schema", json!("2.0")),
            ("config", json!({"update_multi": true})),
            ("body", json!({"elements": [md("…")]})),
        ]);
        let diagnostic = Diagnostic::new(
            DiagnosticSource::Runtime,
            codes::RENDER_ERROR,
            format!("Feishu card name collision on \"{name}\""),
        );
        return Rendered {
            card: FeishuCard::new(json, "…".to_owned()),
            diagnostics: vec![diagnostic],
        };
    }

    let fallback = fallback_text(header.as_deref(), &body);
    let mut root = Map::new();
    root.insert("schema".to_owned(), json!("2.0"));
    root.insert("config".to_owned(), json!({"update_multi": true}));
    if let Some(header) = header.as_deref().filter(|header| !header.is_empty()) {
        root.insert(
            "header".to_owned(),
            json!({
                "title": plain(header),
                "template": "blue",
            }),
        );
    }
    root.insert("body".to_owned(), json!({"elements": body}));
    Rendered {
        card: FeishuCard::new(Value::Object(root), fallback),
        diagnostics: Vec::new(),
    }
}

const MAX_BODY_ELEMENTS: usize = 200;
const MAX_FALLBACK_CHARS: usize = 200;
const MAX_ELEMENT_ID_CHARS: usize = 20;

struct Renderer<'a> {
    snapshot: &'a RuntimeSnapshot,
    element_ids: BTreeMap<String, bool>,
}

impl Renderer<'_> {
    fn state_get(&self, name: &str) -> Option<&CoreValue> {
        self.snapshot
            .state()
            .get(name)
            .or_else(|| self.snapshot.state_defaults().get(name))
    }

    fn state_text(&self, name: &str) -> String {
        self.state_get(name).map(value_to_text).unwrap_or_default()
    }

    fn state_truthy(&self, name: &str) -> bool {
        self.state_get(name).is_some_and(js_truthy)
    }

    fn node_text(&self, node: &Node) -> String {
        match node {
            Node::Value(value) => value_to_text(value),
            Node::Binding(binding) => self.state_text(binding.name()),
            _ => String::new(),
        }
    }

    fn prop_text(&self, component: &ComponentInstance, prop: &str) -> String {
        component
            .prop(prop)
            .map(|node| self.node_text(node))
            .unwrap_or_default()
    }

    fn node_truthy(&self, node: &Node) -> bool {
        match node {
            Node::Value(value) => js_truthy(value),
            Node::Binding(binding) => self.state_truthy(binding.name()),
            _ => false,
        }
    }

    fn node_number(&self, node: &Node) -> f64 {
        let value = match node {
            Node::Value(value) => Some(value),
            Node::Binding(binding) => self.state_get(binding.name()),
            _ => None,
        };
        match value {
            Some(CoreValue::Number(number)) => number.as_f64(),
            Some(CoreValue::String(text)) => text
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())
                .unwrap_or(0.0),
            Some(CoreValue::Bool(true)) => 1.0,
            Some(CoreValue::Bool(false) | CoreValue::Null) | None => 0.0,
            _ => 0.0,
        }
    }

    fn walk_node(&mut self, node: &Node, items: &mut Vec<Item>) {
        match node {
            Node::Component(component) => self.render_component(component, items),
            Node::Array(children) => {
                for child in children {
                    self.walk_node(child, items);
                }
            }
            _ => {}
        }
    }

    fn render_component(&mut self, component: &ComponentInstance, items: &mut Vec<Item>) {
        match component.component() {
            "Root" => {
                for child in component.children() {
                    self.walk_node(child, items);
                }
            }
            "Header" => items.push(Item::Header(self.prop_text(component, "text"))),
            "Section" | "Markdown" => {
                items.push(Item::Element(md(self.prop_text(component, "text"))));
            }
            "Context" => {
                let text = self.prop_text(component, "text");
                items.push(Item::Element(json!({
                    "tag": "div",
                    "text": {
                        "tag": "plain_text",
                        "content": text,
                        "text_size": "notation",
                        "text_color": "grey",
                    },
                })));
            }
            "Divider" => items.push(Item::Element(json!({"tag": "hr"}))),
            "Field" | "Option" | "Button" | "LinkButton" => {}
            "Fields" => self.render_fields(component, items),
            "Quote" => {
                let text = self.prop_text(component, "text");
                items.push(Item::Element(md(format!("> {text}"))));
            }
            "Code" => {
                let text = self.prop_text(component, "text");
                let language = self.prop_text(component, "language");
                items.push(Item::Element(md(format!("```{language}\n{text}\n```"))));
            }
            "List" => self.render_list(component, items),
            "Table" => self.render_table(component, items),
            "Image" => {
                let url = self.prop_text(component, "url");
                let alt = self.prop_text(component, "alt");
                let alt = if alt.is_empty() {
                    "image".to_owned()
                } else {
                    alt
                };
                items.push(Item::Element(md(format!("[{alt}]({url})"))));
            }
            "Chart" => self.render_chart(component, items),
            "Actions" => self.render_actions(component, items),
            "TextInput" | "TextArea" | "NumberInput" | "Select" | "DatePicker" => {
                if let Some(element) = self.render_standalone_control(component) {
                    items.push(Item::Element(element));
                }
            }
            "Form" => {
                if let Some(element) = self.render_form(component) {
                    items.push(Item::Element(element));
                }
            }
            _ => {}
        }
    }

    fn render_fields(&self, component: &ComponentInstance, items: &mut Vec<Item>) {
        let Some(Node::Array(entries)) = component.prop("items") else {
            return;
        };
        let fields = entries
            .iter()
            .filter_map(|entry| match entry {
                Node::Component(field) => Some(field),
                _ => None,
            })
            .take(5)
            .collect::<Vec<_>>();
        if fields.is_empty() {
            return;
        }
        let columns = fields
            .iter()
            .map(|field| {
                let label = self.prop_text(field, "label");
                let value = self.prop_text(field, "value");
                json!({
                    "tag": "column",
                    "width": "weighted",
                    "weight": 1,
                    "elements": [md(format!("**{label}**\n{value}"))],
                })
            })
            .collect::<Vec<_>>();
        items.push(Item::Element(json!({
            "tag": "column_set",
            "flex_mode": "bisect",
            "horizontal_spacing": "8px",
            "columns": columns,
        })));
    }

    fn render_list(&self, component: &ComponentInstance, items: &mut Vec<Item>) {
        let ordered = component
            .prop("ordered")
            .is_some_and(|node| self.node_truthy(node));
        let lines = match component.prop("items") {
            Some(Node::Array(entries)) => entries
                .iter()
                .enumerate()
                .map(|(index, entry)| {
                    let text = self.node_text(entry);
                    if ordered {
                        format!("{}. {text}", index + 1)
                    } else {
                        format!("- {text}")
                    }
                })
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        items.push(Item::Element(md(lines.join("\n"))));
    }

    fn render_table(&self, component: &ComponentInstance, items: &mut Vec<Item>) {
        let headers = match component.prop("headers") {
            Some(Node::Array(entries)) => entries
                .iter()
                .map(|entry| self.node_text(entry))
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let rows = match component.prop("rows") {
            Some(Node::Array(entries)) => entries
                .iter()
                .map(|row| match row {
                    Node::Array(cells) => cells
                        .iter()
                        .map(|cell| self.node_text(cell))
                        .collect::<Vec<_>>(),
                    _ => Vec::new(),
                })
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let width = headers
            .len()
            .max(rows.iter().map(Vec::len).max().unwrap_or(0))
            .max(1);
        let columns = (0..width)
            .map(|index| {
                let display_name = headers
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| format!("Column {}", index + 1));
                json!({
                    "name": format!("c{index}"),
                    "display_name": display_name,
                    "data_type": "text",
                    "horizontal_align": "left",
                    "vertical_align": "top",
                    "width": "auto",
                })
            })
            .collect::<Vec<_>>();
        let table_rows = rows
            .iter()
            .map(|row| {
                let mut mapped = Map::new();
                for index in 0..width {
                    mapped.insert(
                        format!("c{index}"),
                        Value::String(row.get(index).cloned().unwrap_or_default()),
                    );
                }
                Value::Object(mapped)
            })
            .collect::<Vec<_>>();
        let page_size = table_rows.len().clamp(1, 10);
        items.push(Item::Element(json!({
            "tag": "table",
            "page_size": page_size,
            "row_height": "auto",
            "header_style": {
                "text_align": "left",
                "text_size": "normal",
                "background_style": "none",
                "text_color": "grey",
                "bold": true,
                "lines": 1,
            },
            "columns": columns,
            "rows": table_rows,
        })));
    }

    fn render_chart(&mut self, component: &ComponentInstance, items: &mut Vec<Item>) {
        let raw_type = self.prop_text(component, "type");
        let chart_type = if raw_type.is_empty() {
            "bar".to_owned()
        } else {
            raw_type
        };
        let labels = match component.prop("labels") {
            Some(Node::Array(entries)) => entries
                .iter()
                .map(|entry| self.node_text(entry))
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let values = match component.prop("values") {
            Some(Node::Array(entries)) => entries
                .iter()
                .map(|entry| self.node_number(entry))
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let title = self.prop_text(component, "title");
        let element_id = self.element_id(component.path());
        items.push(Item::Element(json!({
            "tag": "chart",
            "element_id": element_id,
            "aspect_ratio": "16:9",
            "chart_spec": vchart(&chart_type, &labels, &values, &title),
        })));
    }

    fn render_actions(&self, component: &ComponentInstance, items: &mut Vec<Item>) {
        let Some(Node::Array(entries)) = component.prop("items") else {
            return;
        };
        let buttons = entries
            .iter()
            .filter_map(|entry| match entry {
                Node::Component(child) => Some(child),
                _ => None,
            })
            .filter_map(|child| match child.component() {
                "LinkButton" => {
                    let label = self.prop_text(child, "label");
                    let url = self.prop_text(child, "url");
                    Some(json!({
                        "tag": "button",
                        "text": plain(label),
                        "type": "default",
                        "behaviors": [{"type": "open_url", "default_url": url}],
                    }))
                }
                "Button" => {
                    let label = self.prop_text(child, "label");
                    let style = self.prop_text(child, "style");
                    let id = child.path().as_str().to_owned();
                    Some(json!({
                        "tag": "button",
                        "text": plain(label),
                        "type": button_style(&style),
                        "name": id,
                        "behaviors": [{"type": "callback", "value": {"actionId": id}}],
                    }))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        if buttons.is_empty() {
            return;
        }
        let columns = buttons
            .into_iter()
            .map(|button| {
                json!({
                    "tag": "column",
                    "width": "auto",
                    "elements": [button],
                })
            })
            .collect::<Vec<_>>();
        items.push(Item::Element(json!({
            "tag": "column_set",
            "flex_mode": "flow",
            "horizontal_spacing": "8px",
            "columns": columns,
        })));
    }

    fn render_standalone_control(&self, component: &ComponentInstance) -> Option<Value> {
        let target = match component.prop("value") {
            Some(Node::Binding(binding)) => binding.name().to_owned(),
            _ => return None,
        };
        let name = field_name(&target);
        let id = component.path().as_str().to_owned();
        let default_value = self.state_text(&target);
        match component.component() {
            "TextInput" | "TextArea" | "NumberInput" => {
                let label = self.prop_text(component, "label");
                let mut element = Map::new();
                element.insert("tag".to_owned(), json!("input"));
                element.insert("name".to_owned(), json!(name));
                element.insert("label".to_owned(), plain(label.clone()));
                element.insert("placeholder".to_owned(), plain(label));
                element.insert("default_value".to_owned(), json!(default_value));
                match component.component() {
                    "TextInput" => {
                        let multiline = component
                            .prop("multiline")
                            .is_some_and(|node| self.node_truthy(node));
                        if multiline {
                            element.insert("input_type".to_owned(), json!("multiline_text"));
                        }
                        element.insert(
                            "behaviors".to_owned(),
                            json!([{"type": "callback", "value": {"actionId": id}}]),
                        );
                    }
                    "TextArea" => {
                        element.insert("input_type".to_owned(), json!("multiline_text"));
                        element.insert(
                            "behaviors".to_owned(),
                            json!([{"type": "callback", "value": {"actionId": id}}]),
                        );
                    }
                    _ => {
                        element.insert("input_type".to_owned(), json!("text"));
                        element.insert(
                            "behaviors".to_owned(),
                            json!([{
                                "type": "callback",
                                "value": {"actionId": id, "kind": "number"},
                            }]),
                        );
                    }
                }
                Some(Value::Object(element))
            }
            "Select" => {
                let options = select_options(component, self, true);
                if options.is_empty() {
                    return None;
                }
                let raw_name = self.prop_text(component, "name");
                let placeholder = if raw_name.is_empty() {
                    "Select".to_owned()
                } else {
                    raw_name
                };
                let current = self.state_text(&target);
                let selected = options
                    .iter()
                    .find(|(value, _)| value == &current)
                    .map(|(_, label)| label.clone());
                let mut element = Map::new();
                element.insert("tag".to_owned(), json!("select_static"));
                element.insert("name".to_owned(), json!(name));
                element.insert("placeholder".to_owned(), plain(placeholder));
                if let Some(selected) = selected {
                    element.insert("initial_option".to_owned(), json!(selected));
                }
                element.insert(
                    "options".to_owned(),
                    Value::Array(
                        options
                            .into_iter()
                            .map(|(value, label)| json!({"text": plain(label), "value": value}))
                            .collect(),
                    ),
                );
                element.insert(
                    "behaviors".to_owned(),
                    json!([{"type": "callback", "value": {"actionId": id}}]),
                );
                Some(Value::Object(element))
            }
            "DatePicker" => {
                let label = self.prop_text(component, "label");
                let placeholder = if label.is_empty() {
                    "Pick a date".to_owned()
                } else {
                    label
                };
                let mut element = Map::new();
                element.insert("tag".to_owned(), json!("date_picker"));
                element.insert("name".to_owned(), json!(name));
                element.insert("placeholder".to_owned(), plain(placeholder));
                if self.state_truthy(&target) {
                    element.insert("initial_date".to_owned(), json!(default_value));
                }
                element.insert(
                    "behaviors".to_owned(),
                    json!([{"type": "callback", "value": {"actionId": id}}]),
                );
                Some(Value::Object(element))
            }
            _ => None,
        }
    }

    fn render_form(&self, component: &ComponentInstance) -> Option<Value> {
        let id = component.path().as_str().to_owned();
        let mut elements = Vec::new();
        if let Some(Node::Array(fields)) = component.prop("fields") {
            for field in fields {
                let Node::Component(field) = field else {
                    continue;
                };
                let Some(target) = binding_target(field.prop("value")) else {
                    continue;
                };
                let kind = match field.component() {
                    "TextArea" => "textarea",
                    "NumberInput" => "number",
                    "Select" => "select",
                    "DatePicker" => "date",
                    _ => "text",
                };
                let label = {
                    let label = self.prop_text(field, "label");
                    if !label.is_empty() {
                        label
                    } else {
                        let name = self.prop_text(field, "name");
                        if !name.is_empty() {
                            name
                        } else {
                            target.to_owned()
                        }
                    }
                };
                let name = field_name(target);
                let initial = self.state_get(target);
                let initial_text = self.state_text(target);
                let element = match kind {
                    "select" => {
                        let options = select_options(field, self, false);
                        let selected = options
                            .iter()
                            .find(|(value, _)| value == &initial_text)
                            .map(|(_, label)| label.clone());
                        let mut element = Map::new();
                        element.insert("tag".to_owned(), json!("select_static"));
                        element.insert("name".to_owned(), json!(name));
                        element.insert(
                            "placeholder".to_owned(),
                            plain(if label.is_empty() {
                                "Enter a value".to_owned()
                            } else {
                                label
                            }),
                        );
                        if let Some(selected) = selected {
                            element.insert("initial_option".to_owned(), json!(selected));
                        }
                        element.insert(
                            "options".to_owned(),
                            Value::Array(
                                options
                                    .into_iter()
                                    .map(|(value, label)| {
                                        json!({"text": plain(label), "value": value})
                                    })
                                    .collect(),
                            ),
                        );
                        Value::Object(element)
                    }
                    "date" => {
                        let mut element = Map::new();
                        element.insert("tag".to_owned(), json!("date_picker"));
                        element.insert("name".to_owned(), json!(name));
                        element.insert(
                            "placeholder".to_owned(),
                            plain(if label.is_empty() {
                                "Pick a date".to_owned()
                            } else {
                                label
                            }),
                        );
                        if initial.is_some_and(js_truthy) {
                            element.insert("initial_date".to_owned(), json!(initial_text));
                        }
                        Value::Object(element)
                    }
                    _ => {
                        let mut element = Map::new();
                        element.insert("tag".to_owned(), json!("input"));
                        element.insert("name".to_owned(), json!(name));
                        element.insert(
                            "label".to_owned(),
                            plain(if label.is_empty() {
                                "Value".to_owned()
                            } else {
                                label.clone()
                            }),
                        );
                        element.insert(
                            "placeholder".to_owned(),
                            plain(if label.is_empty() {
                                "Enter a value".to_owned()
                            } else {
                                label
                            }),
                        );
                        element.insert("default_value".to_owned(), json!(initial_text));
                        if kind == "textarea" {
                            element.insert("input_type".to_owned(), json!("multiline_text"));
                        }
                        Value::Object(element)
                    }
                };
                elements.push(element);
            }
        }
        let submit = self.prop_text(component, "submit");
        let submit = if submit.is_empty() {
            "Submit".to_owned()
        } else {
            submit
        };
        elements.push(json!({
            "tag": "button",
            "name": id,
            "text": plain(submit),
            "type": "primary",
            "form_action_type": "submit",
            "value": {"actionId": id},
        }));
        Some(json!({
            "tag": "form",
            "name": format!("f_{id}"),
            "elements": elements,
        }))
    }

    fn element_id(&mut self, path: &InstancePath) -> String {
        let base = encode_element_id_base(path.as_str());
        let mut candidate = base.clone();
        let mut index = 1usize;
        while self.element_ids.contains_key(&candidate) {
            let suffix = format!("_{index}");
            let max_prefix = MAX_ELEMENT_ID_CHARS.saturating_sub(suffix.chars().count());
            let prefix = base.chars().take(max_prefix).collect::<String>();
            candidate = format!("{prefix}{suffix}");
            index += 1;
        }
        self.element_ids.insert(candidate.clone(), true);
        candidate
    }
}

fn binding_target(node: Option<&Node>) -> Option<&str> {
    match node {
        Some(Node::Binding(binding)) => Some(binding.name()),
        _ => None,
    }
}

fn field_name(target: &str) -> String {
    target.strip_prefix('$').unwrap_or(target).to_owned()
}

fn select_options(
    component: &ComponentInstance,
    renderer: &Renderer<'_>,
    filter_components: bool,
) -> Vec<(String, String)> {
    let Some(Node::Array(entries)) = component.prop("options") else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| match entry {
            Node::Component(option) => Some((
                renderer.prop_text(option, "value"),
                renderer.prop_text(option, "label"),
            )),
            _ if filter_components => None,
            _ => Some((String::new(), String::new())),
        })
        .collect()
}

fn button_style(style: &str) -> &'static str {
    match style {
        "positive" | "primary" => "primary",
        "destructive" | "danger" => "danger",
        _ => "default",
    }
}

fn plain(content: impl Into<String>) -> Value {
    json!({"tag": "plain_text", "content": content.into()})
}

fn md(content: impl Into<String>) -> Value {
    json!({"tag": "markdown", "content": content.into()})
}

fn object(entries: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (key, value) in entries {
        map.insert(key.to_owned(), value);
    }
    Value::Object(map)
}

fn numeric_json(number: f64) -> Value {
    let number = Number::new(number).unwrap_or_else(|| Number::new(0.0).expect("zero is finite"));
    Value::Number(number.to_json())
}

fn vchart(chart_type: &str, labels: &[String], values: &[f64], title: &str) -> Value {
    let data_values = labels
        .iter()
        .enumerate()
        .map(|(index, label)| {
            json!({
                "category": label,
                "value": numeric_json(values.get(index).copied().unwrap_or(0.0)),
            })
        })
        .collect::<Vec<_>>();
    let mut spec = Map::new();
    if chart_type == "pie" {
        spec.insert("type".to_owned(), json!("pie"));
        spec.insert(
            "data".to_owned(),
            json!([{"id": "data", "values": data_values}]),
        );
        spec.insert("categoryField".to_owned(), json!("category"));
        spec.insert("valueField".to_owned(), json!("value"));
    } else {
        let kind = match chart_type {
            "line" => "line",
            "area" => "area",
            _ => "bar",
        };
        spec.insert("type".to_owned(), json!(kind));
        spec.insert(
            "data".to_owned(),
            json!([{"id": "data", "values": data_values}]),
        );
        spec.insert("xField".to_owned(), json!("category"));
        spec.insert("yField".to_owned(), json!("value"));
    }
    if !title.is_empty() {
        spec.insert("title".to_owned(), json!({"text": title}));
    }
    Value::Object(spec)
}

fn value_to_text(value: &CoreValue) -> String {
    match value {
        CoreValue::Null => String::new(),
        CoreValue::Bool(value) => value.to_string(),
        CoreValue::Number(number) => number.to_json().to_string(),
        CoreValue::String(text) => text.clone(),
        CoreValue::Array(items) => items
            .iter()
            .map(value_to_text)
            .collect::<Vec<_>>()
            .join(","),
        CoreValue::Object(_) => "[object Object]".to_owned(),
        _ => String::new(),
    }
}

fn js_truthy(value: &CoreValue) -> bool {
    match value {
        CoreValue::Null => false,
        CoreValue::Bool(value) => *value,
        CoreValue::Number(number) => number.as_f64() != 0.0,
        CoreValue::String(text) => !text.is_empty(),
        CoreValue::Array(_) | CoreValue::Object(_) => true,
        _ => false,
    }
}

fn encode_element_id_base(path: &str) -> String {
    let mut encoded = String::new();
    let mut last_underscore = false;
    for character in path.chars() {
        if character.is_ascii_alphanumeric() {
            encoded.push(character);
            last_underscore = false;
        } else if !last_underscore && !encoded.is_empty() {
            encoded.push('_');
            last_underscore = true;
        }
    }
    while encoded.ends_with('_') {
        encoded.pop();
    }
    let mut encoded = encoded
        .chars()
        .take(MAX_ELEMENT_ID_CHARS)
        .collect::<String>();
    if encoded.is_empty() {
        "el".to_owned()
    } else if !encoded
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_alphabetic())
    {
        encoded.insert_str(0, "el_");
        encoded.chars().take(MAX_ELEMENT_ID_CHARS).collect()
    } else {
        encoded
    }
}

fn find_name_collision(elements: &[Value]) -> Option<String> {
    let mut seen = BTreeMap::new();
    for element in elements {
        if let Some(name) = collect_name_collision(element, &mut seen) {
            return Some(name);
        }
    }
    None
}

fn collect_name_collision(value: &Value, seen: &mut BTreeMap<String, bool>) -> Option<String> {
    match value {
        Value::Object(map) => {
            let tag = map.get("tag").and_then(Value::as_str);
            if matches!(
                tag,
                Some(
                    "input"
                        | "select_static"
                        | "multi_select_static"
                        | "date_picker"
                        | "button"
                        | "form"
                )
            ) {
                if let Some(Value::String(name)) = map.get("name") {
                    if name.is_empty() || seen.contains_key(name) {
                        return Some(name.clone());
                    }
                    seen.insert(name.clone(), true);
                }
            }
            for nested in map.values() {
                if let Some(name) = collect_name_collision(nested, seen) {
                    return Some(name);
                }
            }
            None
        }
        Value::Array(items) => items
            .iter()
            .find_map(|item| collect_name_collision(item, seen)),
        _ => None,
    }
}

fn fallback_text(header: Option<&str>, body: &[Value]) -> String {
    let raw = header
        .filter(|header| !header.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            let text = first_text(body);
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

fn first_text(elements: &[Value]) -> String {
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
            let nested = element
                .get("columns")
                .and_then(Value::as_array)
                .map(|columns| {
                    columns
                        .iter()
                        .flat_map(|column| {
                            column
                                .get("elements")
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default()
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let nested_text = first_text(&nested);
            if !nested_text.is_empty() {
                return nested_text;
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
