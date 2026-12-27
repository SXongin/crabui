//! Feishu model-facing system prompt generation.
//!
//! [`feishu_system_prompt`] delegates to core
//! [`generate_system_prompt`](crabui::generate_system_prompt) with the Feishu
//! library and the caller's [`PromptOptions`] intact, appending the fixed
//! Feishu card rules through the append-only additional-rules interface. The
//! two tool rules are appended only when supplied tool descriptors are taught
//! by the effective prompt.

use crabui::{PromptOptions, generate_system_prompt};

const FEISHU_RULES: [&str; 8] = [
    "Write every statement on its own top-level line as `name = Expression`. NEVER put a `name = ...` assignment inside an array or inside Root([...]).",
    "Arrays (Root's children, Actions items, Select options, Form fields) contain only references or inline components - never assignments.",
    "Everything renders into ONE Feishu card that updates in place when the user interacts. Compose a coherent card.",
    "Use ONE Header at the top; it becomes the card title.",
    "Forms are INLINE: put TextInput/TextArea/NumberInput/Select/DatePicker inside Form, with one submit label. The form's callback returns every field at once.",
    "Prefer a native Table for tabular data and Chart for visuals; at most 5 of each per card.",
    "Keep the card within 200 elements.",
    "Image renders as a labelled link on Feishu (native images need an uploaded img_key); use it only when a link is acceptable.",
];

const TOOL_RULES: [&str; 2] = [
    "Reference Query results using the exact field names from each tool's output signature; do not invent wrapper fields.",
    "When a Select feeds a Mutation argument that needs an id, make each Option's value that id.",
];

fn has_effective_tools(options: &PromptOptions) -> bool {
    !options.tool_descriptors().is_empty() && options.tool_calls_setting() != Some(false)
}

/// Generates the Feishu system prompt for the caller's [`PromptOptions`].
///
/// The Feishu component library is generated through core
/// [`generate_system_prompt`](crabui::generate_system_prompt) with the caller's
/// tools, preamble, examples, edit/inline settings, tri-state tool/binding
/// settings, and additional rules preserved. The fixed Feishu card rules are
/// appended as additional rules after any caller-supplied rules. When the
/// effective prompt includes supplied tool descriptors (tools are present and
/// not disabled with `tool_calls(false)`), the two Feishu tool rules are
/// appended after the card rules.
pub fn feishu_system_prompt(options: &PromptOptions) -> String {
    let library = crate::feishu_library()
        .validate()
        .expect("the built-in Feishu library spec must validate");
    let mut prompt_options = options.clone();
    for rule in FEISHU_RULES {
        prompt_options.push_additional_rule(rule);
    }
    if has_effective_tools(options) {
        for rule in TOOL_RULES {
            prompt_options.push_additional_rule(rule);
        }
    }
    generate_system_prompt(&library, &prompt_options)
}
