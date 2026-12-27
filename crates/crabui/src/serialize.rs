//! Canonical serialization of an evaluated OpenUI program back to source.
//!
//! Serialization works from the public evaluated program view and the
//! validated library (`language.md` §9.2). The entry statement is emitted
//! first, named components follow as their own statements ordered children
//! before parents, props follow schema order with `null` holding unfilled
//! positions and trailing optional nulls trimmed, object keys are quoted only
//! when they are not valid identifiers, and state declarations follow the
//! component statements. Query and mutation statements do not round-trip.
//!
//! ```
//! use crabui::{LibrarySpec, parse, serialize};
//!
//! let library = LibrarySpec::from_json_str(r##"{
//!   "root": "Stack",
//!   "schema": {
//!     "properties": {
//!       "Stack": { "$ref": "#/$defs/Stack" },
//!       "Text": { "$ref": "#/$defs/Text" }
//!     },
//!     "$defs": {
//!       "Stack": {
//!         "type": "object",
//!         "properties": {
//!           "children": {
//!             "type": "array",
//!             "items": { "anyOf": [{ "$ref": "#/$defs/Text" }] }
//!           }
//!         },
//!         "required": ["children"]
//!       },
//!       "Text": {
//!         "type": "object",
//!         "properties": { "text": { "type": "string" } },
//!         "required": ["text"]
//!       }
//!     }
//!   },
//!   "components": {
//!     "Stack": { "signature": "Stack(children: any[])" },
//!     "Text": { "signature": "Text(text: string)" }
//!   }
//! }"##)
//! .expect("valid library JSON")
//! .validate()
//! .expect("valid library spec");
//!
//! let snapshot = parse("root = Stack([Text(\"Hello\")])\n", &library);
//! assert_eq!(
//!     serialize(&snapshot, &library),
//!     "root = Stack([Text(\"Hello\")])\n"
//! );
//! ```

use std::collections::HashSet;

use crate::library::ValidatedLibrary;
use crate::parser::{
    ActionCall, ComponentInstance, EvaluatedAction, EvaluatedTree, Node, ProgramSnapshot,
    format_number,
};
use crate::value::{Object, Value};

/// Serializes a parsed program snapshot to canonical OpenUI Lang source.
///
/// The entry statement is written first, other named components become
/// statements ordered children before parents, state declarations follow
/// component statements, and query/mutation statements are omitted.
pub fn serialize(program: &ProgramSnapshot, library: &ValidatedLibrary) -> String {
    serialize_tree(program.evaluated_tree(), program.state_defaults(), library)
}

/// Serializes an evaluated tree and its state defaults to canonical OpenUI
/// Lang source.
///
/// This is the rendered-tree entry point used by [`serialize`] and by later
/// runtime-facing convenience wrappers that hold the same evaluated tree and
/// state defaults.
pub fn serialize_tree(
    tree: &EvaluatedTree,
    state_defaults: &Object,
    library: &ValidatedLibrary,
) -> String {
    let mut lines = Vec::new();
    if let Some(Node::Component(root)) = tree.root() {
        let root_name = root_statement_name(root);
        let mut serializer = Serializer {
            library,
            tree,
            root_name,
            named_statements: Vec::new(),
            collected: HashSet::new(),
        };
        serializer.collect_named_in_children(root);
        lines.push(format!(
            "{} = {}",
            serializer.root_name,
            serializer.serialize_component_call(root)
        ));
        for (name, component) in &serializer.named_statements {
            lines.push(format!(
                "{name} = {}",
                serializer.serialize_component_call(component)
            ));
        }
    }
    for (name, value) in state_defaults.iter() {
        lines.push(format!("{name} = {}", serialize_value(value)));
    }
    let mut output = String::new();
    for line in lines {
        output.push_str(&line);
        output.push('\n');
    }
    output
}

struct Serializer<'a> {
    library: &'a ValidatedLibrary,
    tree: &'a EvaluatedTree,
    root_name: String,
    named_statements: Vec<(String, &'a ComponentInstance)>,
    collected: HashSet<String>,
}

impl<'a> Serializer<'a> {
    fn named_statement_name<'b>(&'b self, component: &'b ComponentInstance) -> Option<&'b str> {
        let origin = self.tree.component_origin(component.path())?;
        if origin == self.root_name || !is_identifier(origin) {
            return None;
        }
        Some(origin)
    }

    fn collect_named_in_children(&mut self, component: &'a ComponentInstance) {
        for prop in component.props() {
            self.collect_named_in_node(prop.value());
        }
    }

    fn collect_named_in_node(&mut self, node: &'a Node) {
        match node {
            Node::Component(component) => {
                if let Some(name) = self.named_statement_name(component).map(str::to_owned) {
                    if !self.collected.insert(name.clone()) {
                        return;
                    }
                    self.collect_named_in_children(component);
                    self.named_statements.push((name, component));
                } else {
                    self.collect_named_in_children(component);
                }
            }
            Node::Array(items) => {
                for item in items {
                    self.collect_named_in_node(item);
                }
            }
            Node::Object(entries) => {
                for (_, value) in entries {
                    self.collect_named_in_node(value);
                }
            }
            Node::Action(action) => {
                for call in action.calls() {
                    for argument in call.args() {
                        self.collect_named_in_node(argument);
                    }
                }
            }
            Node::Value(_) | Node::Binding(_) => {}
        }
    }

    fn serialize_component_call(&self, component: &ComponentInstance) -> String {
        let args = self.serialize_component_args(component);
        format!("{}({})", component.component(), args)
    }

    fn serialize_component_args(&self, component: &ComponentInstance) -> String {
        let Some(schema) = self.library.component(component.component()) else {
            let args: Vec<String> = component
                .props()
                .iter()
                .map(|prop| self.serialize_node(prop.value()))
                .collect();
            return args.join(", ");
        };
        let evaluated = component.props();
        let mut last = None;
        for (index, prop_schema) in schema.props.iter().enumerate() {
            let value = evaluated
                .iter()
                .find(|prop| prop.name() == prop_schema.name)
                .map(|prop| prop.value());
            let required = prop_schema.required;
            let keep = required || value.is_some_and(|node| !is_null_node(node));
            if keep {
                last = Some(index);
            }
        }
        let Some(last) = last else {
            return String::new();
        };
        let mut args = Vec::with_capacity(last + 1);
        for prop_schema in schema.props.iter().take(last + 1) {
            let value = evaluated
                .iter()
                .find(|prop| prop.name() == prop_schema.name)
                .map(|prop| prop.value());
            match value {
                Some(node) => args.push(self.serialize_node(node)),
                None => args.push("null".to_owned()),
            }
        }
        args.join(", ")
    }

    fn serialize_node(&self, node: &Node) -> String {
        match node {
            Node::Value(value) => serialize_value(value),
            Node::Component(component) => match self.named_statement_name(component) {
                Some(name) => name.to_owned(),
                None => self.serialize_component_call(component),
            },
            Node::Binding(binding) => binding.name().to_owned(),
            Node::Action(action) => self.serialize_action(action),
            Node::Array(items) => format!(
                "[{}]",
                items
                    .iter()
                    .map(|item| self.serialize_node(item))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Node::Object(entries) => format!(
                "{{{}}}",
                entries
                    .iter()
                    .map(|(key, value)| {
                        format!(
                            "{}: {}",
                            serialize_object_key(key),
                            self.serialize_node(value)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    fn serialize_action(&self, action: &EvaluatedAction) -> String {
        let calls = action.calls();
        if calls.len() == 1 {
            return self.serialize_action_call(&calls[0]);
        }
        let calls = calls
            .iter()
            .map(|call| self.serialize_action_call(call))
            .collect::<Vec<_>>()
            .join(", ");
        format!("Action([{calls}])")
    }

    fn serialize_action_call(&self, call: &ActionCall) -> String {
        let args = call
            .args()
            .iter()
            .enumerate()
            .map(|(index, argument)| self.serialize_action_argument(call.name(), index, argument))
            .collect::<Vec<_>>()
            .join(", ");
        format!("@{}({args})", call.name())
    }

    fn serialize_action_argument(&self, name: &str, index: usize, argument: &Node) -> String {
        let raw_target = match name {
            "Set" => index == 0,
            "Reset" => true,
            "Run" => index == 0,
            _ => false,
        };
        if raw_target {
            if let Node::Value(Value::String(text)) = argument {
                if is_reference_name(text) {
                    return text.clone();
                }
            }
        }
        self.serialize_node(argument)
    }
}

fn root_statement_name(root: &ComponentInstance) -> String {
    let path = root.path().as_str();
    let base = path.split(['.', '[']).next().unwrap_or_default();
    if is_identifier(base) {
        base.to_owned()
    } else {
        "root".to_owned()
    }
}

fn is_null_node(node: &Node) -> bool {
    matches!(node, Node::Value(Value::Null))
}

fn serialize_value(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => format_number(number.as_f64()),
        Value::String(text) => quote_string(text),
        Value::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(serialize_value)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Object(object) => format!(
            "{{{}}}",
            object
                .iter()
                .map(|(key, value)| {
                    format!("{}: {}", serialize_object_key(key), serialize_value(value))
                })
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn serialize_object_key(key: &str) -> String {
    if is_identifier(key) && !matches!(key, "true" | "false" | "null") {
        key.to_owned()
    } else {
        quote_string(key)
    }
}

fn quote_string(text: &str) -> String {
    serde_json::to_string(text).expect("serializing a string to JSON cannot fail")
}

fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn is_reference_name(name: &str) -> bool {
    match name.strip_prefix('$') {
        Some(rest) => is_identifier(rest),
        None => is_identifier(name),
    }
}
