//! Deterministic OpenUI 1.0 system prompt generation.
//!
//! [`generate_system_prompt`] turns a [`crate::library::ValidatedLibrary`] and a set of
//! [`PromptOptions`] into the system prompt described by `prompt.md` sections
//! 4 and 5. Output is deterministic: the same library and options always
//! produce byte-identical English text.

mod options;
mod render;

pub use options::{PromptOptions, ToolDescriptor};
pub use render::generate_system_prompt;
