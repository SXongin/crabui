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

/// Options controlling which OpenUI 1.0 features the generated prompt teaches.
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
