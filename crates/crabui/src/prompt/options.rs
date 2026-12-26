//! Prompt option types.

use serde_json::Value;

/// One tool descriptor accepted by [`PromptOptions::tools`].
///
/// A descriptor may be just a tool name or carry a description, input and
/// output JSON Schemas, and host annotations.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDescriptor {
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) input_schema: Option<Value>,
    pub(crate) output_schema: Option<Value>,
    pub(crate) annotations: Option<Value>,
}

impl ToolDescriptor {
    /// Creates a name-only tool descriptor.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: None,
            input_schema: None,
            output_schema: None,
            annotations: None,
        }
    }

    /// Sets the tool description.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Sets the tool input JSON Schema.
    pub fn input_schema(mut self, schema: impl Into<Value>) -> Self {
        self.input_schema = Some(schema.into());
        self
    }

    /// Sets the tool output JSON Schema.
    pub fn output_schema(mut self, schema: impl Into<Value>) -> Self {
        self.output_schema = Some(schema.into());
        self
    }

    /// Sets the tool annotations value.
    pub fn annotations(mut self, annotations: impl Into<Value>) -> Self {
        self.annotations = Some(annotations.into());
        self
    }

    /// Tool name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Optional tool description.
    pub fn description_text(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Optional input JSON Schema.
    pub fn input_schema_value(&self) -> Option<&Value> {
        self.input_schema.as_ref()
    }

    /// Optional output JSON Schema.
    pub fn output_schema_value(&self) -> Option<&Value> {
        self.output_schema.as_ref()
    }

    /// Optional annotations value.
    pub fn annotations_value(&self) -> Option<&Value> {
        self.annotations.as_ref()
    }
}

impl From<&str> for ToolDescriptor {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<String> for ToolDescriptor {
    fn from(name: String) -> Self {
        Self::new(name)
    }
}

/// Options controlling which OpenUI 1.0 features the generated prompt teaches.
///
/// `tool_calls` and `bindings` are tri-state: unset resolves from the other
/// options, while an explicit `false` always wins.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct PromptOptions {
    pub(crate) tool_calls: Option<bool>,
    pub(crate) bindings: Option<bool>,
    pub(crate) builtin_functions: bool,
    pub(crate) edit_mode: bool,
    pub(crate) inline_mode: bool,
    pub(crate) tools: Vec<ToolDescriptor>,
    pub(crate) preamble: Option<String>,
    pub(crate) examples: Vec<String>,
    pub(crate) tool_examples: Vec<String>,
    pub(crate) additional_rules: Vec<String>,
}

impl PromptOptions {
    /// Sets whether `Query`, `Mutation`, and `@Run` are taught.
    ///
    /// When unset, tool calls are on exactly when at least one tool descriptor
    /// is supplied.
    pub fn tool_calls(mut self, value: impl Into<Option<bool>>) -> Self {
        self.tool_calls = value.into();
        self
    }

    /// Sets whether state variables, `@Set`, `@Reset`, and `$binding` props are
    /// taught.
    ///
    /// When unset, bindings are on exactly when effective tool calls are on.
    pub fn bindings(mut self, value: impl Into<Option<bool>>) -> Self {
        self.bindings = value.into();
        self
    }

    /// Sets whether built-in functions are listed even when tool calls and
    /// bindings are both off.
    pub fn builtin_functions(mut self, enabled: bool) -> Self {
        self.builtin_functions = enabled;
        self
    }

    /// Sets whether edit-mode guidance is included.
    pub fn edit_mode(mut self, enabled: bool) -> Self {
        self.edit_mode = enabled;
        self
    }

    /// Sets whether inline-mode guidance is included.
    pub fn inline_mode(mut self, enabled: bool) -> Self {
        self.inline_mode = enabled;
        self
    }

    /// Replaces the tool descriptors.
    pub fn tools<I, T>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = T>,
        T: Into<ToolDescriptor>,
    {
        self.tools = tools.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the custom preamble text.
    pub fn preamble(mut self, preamble: impl Into<String>) -> Self {
        self.preamble = Some(preamble.into());
        self
    }

    /// Replaces the general examples.
    pub fn examples<I, S>(mut self, examples: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.examples = examples.into_iter().map(Into::into).collect();
        self
    }

    /// Replaces the tool-specific examples.
    pub fn tool_examples<I, S>(mut self, examples: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tool_examples = examples.into_iter().map(Into::into).collect();
        self
    }

    /// Replaces the additional rules.
    pub fn additional_rules<I, S>(mut self, rules: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.additional_rules = rules.into_iter().map(Into::into).collect();
        self
    }

    /// Appends one additional rule without replacing existing rules or any
    /// other option.
    pub fn push_additional_rule(&mut self, rule: impl Into<String>) {
        self.additional_rules.push(rule.into());
    }

    /// Raw tri-state `tool_calls` setting.
    pub fn tool_calls_setting(&self) -> Option<bool> {
        self.tool_calls
    }

    /// Raw tri-state `bindings` setting.
    pub fn bindings_setting(&self) -> Option<bool> {
        self.bindings
    }

    /// Whether `builtin_functions` is enabled.
    pub fn builtin_functions_enabled(&self) -> bool {
        self.builtin_functions
    }

    /// Whether edit mode is enabled.
    pub fn edit_mode_enabled(&self) -> bool {
        self.edit_mode
    }

    /// Whether inline mode is enabled.
    pub fn inline_mode_enabled(&self) -> bool {
        self.inline_mode
    }

    /// Supplied tool descriptors.
    pub fn tool_descriptors(&self) -> &[ToolDescriptor] {
        &self.tools
    }

    /// Supplied custom preamble text.
    pub fn preamble_text(&self) -> Option<&str> {
        self.preamble.as_deref()
    }

    /// General examples in order.
    pub fn examples_list(&self) -> &[String] {
        &self.examples
    }

    /// Tool-specific examples in order.
    pub fn tool_examples_list(&self) -> &[String] {
        &self.tool_examples
    }

    /// Additional rules in order.
    pub fn additional_rules_list(&self) -> &[String] {
        &self.additional_rules
    }
}
