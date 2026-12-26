//! Public-API tests for deterministic OpenUI 1.0 system prompt generation.

#[allow(dead_code)]
mod common;

use crabui::library::{LibrarySpec, ValidatedLibrary};
use crabui::prompt::{PromptOptions, generate_system_prompt};
use serde_json::{Value, json};

fn validate(value: Value) -> ValidatedLibrary {
    LibrarySpec::from_json_value(value)
        .expect("test library must have a valid spec shape")
        .validate()
        .expect("test library must validate")
}

fn vendored_library() -> ValidatedLibrary {
    LibrarySpec::from_json_str(&common::load_library_text())
        .expect("vendored library must parse")
        .validate()
        .expect("vendored library must validate")
}

fn index_of(prompt: &str, needle: &str) -> usize {
    prompt
        .find(needle)
        .unwrap_or_else(|| panic!("prompt must contain {needle:?}\n--- prompt ---\n{prompt}"))
}

#[test]
fn default_prompt_lists_components_and_library_calls_without_gated_features() {
    let library = vendored_library();
    let options = PromptOptions::default();
    let prompt = generate_system_prompt(&library, &options);
    let again = generate_system_prompt(&library, &options);
    assert_eq!(prompt, again, "prompt generation must be deterministic");

    assert!(
        prompt.contains("`root`"),
        "syntax rules must teach the root entry statement"
    );
    assert!(
        prompt.contains("positional"),
        "syntax rules must teach positional arguments"
    );

    let expected_lines = [
        "Stack(children: (Stack | Card | Text | Tag | Metric | Button | Form | Input | Select | SelectItem | Table | Col)[], direction?: \"row\" | \"column\") — Lays out children in a column or a row",
        "Card(title: string, children?: (Stack | Card | Text | Tag | Metric | Button | Form | Input | Select | SelectItem | Table | Col)[]) — A titled container",
        "Text(text: string, variant?: \"body\" | \"heading\") — A run of text",
        "Button(label: string, action?: ActionExpression, variant?: \"primary\" | \"secondary\", share?: @CopyToClipboard | @OpenUrl) — A clickable button",
        "Input(name: string, placeholder?: string, value?: $binding<string>, rules?: {}) — A text field",
    ];
    let mut previous = 0usize;
    for line in expected_lines {
        let position = index_of(&prompt, line);
        assert!(
            position >= previous,
            "component order must follow the library components list ({line})"
        );
        previous = position;
    }

    assert!(
        prompt.contains("Upper(text: string) → string — The text in upper case"),
        "custom functions must be listed with signature and description"
    );
    assert!(
        prompt.contains("CopyToClipboard(text: string) — Copies text to the clipboard"),
        "custom actions must be listed with signature and description"
    );

    for forbidden in [
        "Query(",
        "Mutation(",
        "@Run",
        "@Count",
        "$variable",
        "## Edit Mode",
        "## Inline Mode",
    ] {
        assert!(
            !prompt.contains(forbidden),
            "default options must not teach disabled feature {forbidden:?}\n--- prompt ---\n{prompt}"
        );
    }
}

#[test]
fn components_without_actions_do_not_get_an_action_section() {
    let library = validate(json!({
        "root": "Label",
        "schema": {
            "properties": {
                "Label": {"$ref": "#/$defs/Label"}
            },
            "$defs": {
                "Label": {
                    "type": "object",
                    "description": "Plain text",
                    "properties": {
                        "text": {"type": "string"}
                    },
                    "required": ["text"]
                }
            }
        },
        "components": {
            "Label": {"signature": "Label(text: string)", "description": "Plain text"}
        }
    }));
    let prompt = generate_system_prompt(&library, &PromptOptions::default());
    assert!(prompt.contains("Label(text: string) — Plain text"));
    assert!(
        !prompt.contains("## Actions"),
        "libraries without action slots or custom actions should not teach actions"
    );
}
