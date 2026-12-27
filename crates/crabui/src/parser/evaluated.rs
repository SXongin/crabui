//! Public read-only evaluated-tree vocabulary shared with later runtime APIs.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use crate::value::Value;

/// Deterministic identifier for an evaluated component instance.
///
/// Paths start with the entry statement name and append child positions such
/// as `.children[0]` for props and array elements, `.entries[0]` for object
/// entries, and `.args[0]` for call arguments. Prop name segments escape `%`,
/// `.`, `[`, and `]` as `%25`, `%2E`, `%5B`, and `%5D`, so arbitrary library
/// prop names cannot collide with generated path syntax. The string encoding
/// is stable and round-trips through [`Display`](fmt::Display) and [`FromStr`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InstancePath(String);

impl InstancePath {
    pub(super) fn from_string(path: String) -> Self {
        Self(path)
    }

    /// Returns the stable string encoding of this path.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for InstancePath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for InstancePath {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.is_empty() {
            return Err("instance path must not be empty".to_owned());
        }
        Ok(Self(value.to_owned()))
    }
}

/// A two-way binding to a state variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    name: String,
}

impl Binding {
    pub(super) fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }

    /// Bound state variable name, including its leading `$`.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// One evaluated action call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionCall {
    name: String,
    args: Vec<Node>,
}

impl ActionCall {
    pub(super) fn new(name: impl Into<String>, args: Vec<Node>) -> Self {
        Self {
            name: name.into(),
            args,
        }
    }

    /// Action name without its leading `@`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Evaluated positional action arguments in source order.
    pub fn args(&self) -> &[Node] {
        &self.args
    }
}

/// An evaluated action expression holding one or more action calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluatedAction {
    calls: Vec<ActionCall>,
}

impl EvaluatedAction {
    pub(super) fn new(calls: Vec<ActionCall>) -> Self {
        Self { calls }
    }

    pub(super) fn single(call: ActionCall) -> Self {
        Self { calls: vec![call] }
    }

    /// Action calls in evaluation order.
    pub fn calls(&self) -> &[ActionCall] {
        &self.calls
    }
}

/// One evaluated node in the program tree.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Node {
    /// A plain finite OpenUI value.
    Value(Value),
    /// A component instance.
    Component(ComponentInstance),
    /// A two-way state binding.
    Binding(Binding),
    /// An evaluated action expression.
    Action(EvaluatedAction),
    /// An ordered array that may contain components, actions, or bindings.
    Array(Vec<Node>),
    /// An ordered object that may contain components, actions, or bindings.
    Object(Vec<(String, Node)>),
}

impl Node {
    pub(super) fn to_plain_value(&self) -> Option<Value> {
        match self {
            Self::Value(value) => Some(value.clone()),
            Self::Array(items) => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(item.to_plain_value()?);
                }
                Some(Value::Array(values))
            }
            Self::Object(entries) => {
                let mut object = crate::value::Object::with_capacity(entries.len());
                for (key, value) in entries {
                    object.insert(key.clone(), value.to_plain_value()?);
                }
                Some(Value::Object(object))
            }
            _ => None,
        }
    }
}

/// One named evaluated component prop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluatedProp {
    name: String,
    value: Node,
}

impl EvaluatedProp {
    pub(super) fn new(name: impl Into<String>, value: Node) -> Self {
        Self {
            name: name.into(),
            value,
        }
    }

    /// Prop name in schema declaration order.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Evaluated prop value.
    pub fn value(&self) -> &Node {
        &self.value
    }
}

/// One evaluated component instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentInstance {
    path: InstancePath,
    component: String,
    props: Vec<EvaluatedProp>,
}

impl ComponentInstance {
    pub(super) fn new(
        path: InstancePath,
        component: impl Into<String>,
        props: Vec<EvaluatedProp>,
    ) -> Self {
        Self {
            path,
            component: component.into(),
            props,
        }
    }

    /// Deterministic instance path.
    pub fn path(&self) -> &InstancePath {
        &self.path
    }

    /// Library component name.
    pub fn component(&self) -> &str {
        &self.component
    }

    /// Evaluate props in schema order.
    pub fn props(&self) -> &[EvaluatedProp] {
        &self.props
    }

    /// Looks up one evaluated prop by name.
    pub fn prop(&self, name: &str) -> Option<&Node> {
        self.props
            .iter()
            .find(|prop| prop.name == name)
            .map(|prop| &prop.value)
    }

    /// Evaluated children of this component, when its `children` prop is an
    /// array.
    pub fn children(&self) -> &[Node] {
        self.props
            .iter()
            .find(|prop| prop.name == "children")
            .and_then(|prop| match &prop.value {
                Node::Array(items) => Some(items.as_slice()),
                _ => None,
            })
            .unwrap_or(&[])
    }
}

/// The evaluated program tree, whose root is present when something renders.
#[derive(Debug, Clone, Default)]
pub struct EvaluatedTree {
    root: Option<Node>,
    origins: BTreeMap<String, String>,
}

impl PartialEq for EvaluatedTree {
    fn eq(&self, other: &Self) -> bool {
        self.root == other.root
    }
}

impl Eq for EvaluatedTree {}

impl EvaluatedTree {
    pub(super) fn new(root: Option<Node>, origins: BTreeMap<String, String>) -> Self {
        Self { root, origins }
    }

    /// Source statement name that directly produced the component at `path`,
    /// when serialization can preserve that named statement.
    pub(crate) fn component_origin(&self, path: &InstancePath) -> Option<&str> {
        self.origins.get(path.as_str()).map(String::as_str)
    }

    /// Root node when the program has a renderable entry.
    pub fn root(&self) -> Option<&Node> {
        self.root.as_ref()
    }

    /// Returns `true` when nothing renders.
    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }
}
