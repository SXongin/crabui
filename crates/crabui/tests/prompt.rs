//! Public-API tests for deterministic OpenUI 1.0 system prompt generation.

#[allow(dead_code)]
mod common;

use crabui::library::{LibrarySpec, ValidatedLibrary};
use crabui::prompt::{PromptOptions, ToolDescriptor, generate_system_prompt};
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
        "Input(name: string, placeholder?: string, value?: string, rules?: {}) — A text field",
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
        "$binding<",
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

fn signature_library() -> ValidatedLibrary {
    validate(json!({
        "root": "Widget",
        "schema": {
            "properties": {
                "Widget": {"$ref": "#/$defs/Widget"}
            },
            "$defs": {
                "Widget": {
                    "type": "object",
                    "description": "A richly typed widget",
                    "properties": {
                        "name": {"type": "string"},
                        "active": {"type": "boolean"},
                        "mode": {"type": "string", "enum": ["compact", "wide"]},
                        "tags": {"type": "array", "items": {"type": "string"}},
                        "config": {
                            "type": "object",
                            "properties": {
                                "enabled": {"type": "boolean"},
                                "label": {"type": "string"}
                            },
                            "required": ["enabled"]
                        },
                        "choice": {"anyOf": [{"type": "string"}, {"type": "number"}]}
                    },
                    "required": ["name", "active"]
                }
            }
        },
        "components": {
            "Widget": {
                "signature": "Widget(name: $binding<string>, active: boolean, mode: string)",
                "description": "Stored widget description"
            }
        }
    }))
}

fn synthetic_library() -> ValidatedLibrary {
    validate(json!({
        "id": "studio",
        "version": "2.4.0",
        "root": "Card",
        "schema": {
            "properties": {
                "Card": {"$ref": "#/$defs/Card"},
                "Badge": {"$ref": "#/$defs/Badge"},
                "Button": {"$ref": "#/$defs/Button"},
                "Selector": {"$ref": "#/$defs/Selector"}
            },
            "$defs": {
                "Card": {
                    "type": "object",
                    "description": "Schema card description",
                    "properties": {
                        "title": {"type": "string"},
                        "children": {
                            "type": "array",
                            "items": {
                                "anyOf": [
                                    {"$ref": "#/$defs/Card"},
                                    {"$ref": "#/$defs/Badge"},
                                    {"$ref": "#/$defs/Button"},
                                    {"$ref": "#/$defs/Selector"}
                                ]
                            }
                        }
                    },
                    "required": ["title"]
                },
                "Badge": {
                    "type": "object",
                    "description": "Schema badge description",
                    "properties": {
                        "label": {"type": "string"},
                        "tone": {"type": "string", "enum": ["info", "warning"]}
                    },
                    "required": ["label"]
                },
                "Button": {
                    "type": "object",
                    "description": "Schema button description",
                    "properties": {
                        "label": {"type": "string"},
                        "action": {"$ref": "#/$defs/ActionExpression"},
                        "share": {
                            "anyOf": [
                                {"$ref": "#/$defs/CopyToClipboard"},
                                {"$ref": "#/$defs/OpenUrl"}
                            ]
                        }
                    },
                    "required": ["label"]
                },
                "Selector": {
                    "type": "object",
                    "description": "Schema selector description",
                    "properties": {
                        "options": {"type": "array", "items": {"type": "string"}},
                        "value": {"type": "string"}
                    },
                    "required": ["options"]
                },
                "ActionExpression": {
                    "anyOf": [
                        {
                            "type": "object",
                            "properties": {
                                "type": {"type": "string", "const": "open_url"},
                                "url": {"type": "string"}
                            },
                            "required": ["type", "url"]
                        }
                    ]
                },
                "CopyToClipboard": {
                    "type": "object",
                    "properties": {
                        "type": {"type": "string", "const": "CopyToClipboard"},
                        "params": {
                            "type": "object",
                            "properties": {"text": {"type": "string"}},
                            "required": ["text"]
                        }
                    },
                    "required": ["type", "params"]
                },
                "OpenUrl": {
                    "type": "object",
                    "properties": {
                        "type": {"type": "string", "const": "open_url"},
                        "url": {"type": "string"}
                    },
                    "required": ["type", "url"]
                }
            },
            "functions": {
                "Format": {
                    "description": "Schema function description",
                    "params": {
                        "type": "object",
                        "properties": {"value": {"type": "string"}},
                        "required": ["value"]
                    },
                    "returns": {"type": "string"}
                }
            },
            "actions": {
                "CopyToClipboard": {
                    "description": "Schema action description",
                    "params": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                        "required": ["text"]
                    }
                }
            }
        },
        "components": {
            "Card": {"signature": "Card()", "description": "Stored card description"},
            "Badge": {"signature": "Badge()", "description": "Stored badge description"},
            "Button": {"signature": "Button()", "description": "Stored button description"},
            "Selector": {
                "signature": "Selector(options: number, value: $binding<string>)",
                "description": "Stored selector description"
            }
        },
        "componentGroups": [
            {
                "name": "Layout",
                "components": ["Card"],
                "notes": ["Keep page structure in Layout components."]
            },
            {
                "name": "Controls",
                "components": ["Button", "Selector"]
            }
        ],
        "functions": {
            "Format": {"signature": "Format()", "description": "Stored function description"}
        },
        "actions": {
            "CopyToClipboard": {
                "signature": "CopyToClipboard()",
                "description": "Stored action description"
            }
        }
    }))
}

#[test]
fn prompt_options_builders_and_accessors_cover_every_option() {
    let detailed = ToolDescriptor::new("fetch_orders")
        .description("Fetches orders")
        .input_schema(json!({
            "type": "object",
            "properties": {
                "query": {"type": "string"},
                "limit": {"type": "number"}
            },
            "required": ["query"]
        }))
        .output_schema(json!({
            "type": "object",
            "properties": {
                "total": {"type": "number"},
                "rows": {"type": "array"}
            },
            "required": ["total", "rows"]
        }))
        .annotations(json!({"readOnlyHint": true}));

    assert_eq!(detailed.name(), "fetch_orders");
    assert_eq!(detailed.description_text(), Some("Fetches orders"));
    assert_eq!(
        detailed.input_schema_value(),
        Some(&json!({
            "type": "object",
            "properties": {
                "query": {"type": "string"},
                "limit": {"type": "number"}
            },
            "required": ["query"]
        }))
    );
    assert!(detailed.output_schema_value().is_some());
    assert_eq!(
        detailed.annotations_value(),
        Some(&json!({"readOnlyHint": true}))
    );
    assert_eq!(ToolDescriptor::from("search").name(), "search");
    assert_eq!(ToolDescriptor::from("search".to_owned()).name(), "search");

    let mut options = PromptOptions::default()
        .tool_calls(Some(true))
        .bindings(false)
        .builtin_functions(true)
        .edit_mode(true)
        .inline_mode(true)
        .tools([ToolDescriptor::from("search"), detailed])
        .preamble("Host preamble.")
        .examples(["Example one"])
        .tool_examples(["Tool example one"])
        .additional_rules(["Rule one"]);
    options.push_additional_rule("Rule two");

    assert_eq!(options.tool_calls_setting(), Some(true));
    assert_eq!(options.bindings_setting(), Some(false));
    assert!(options.builtin_functions_enabled());
    assert!(options.edit_mode_enabled());
    assert!(options.inline_mode_enabled());
    assert_eq!(options.tool_descriptors().len(), 2);
    assert_eq!(options.preamble_text(), Some("Host preamble."));
    assert_eq!(options.examples_list(), ["Example one"]);
    assert_eq!(options.tool_examples_list(), ["Tool example one"]);
    assert_eq!(options.additional_rules_list(), ["Rule one", "Rule two"]);
    assert_eq!(options.clone(), options);

    let empty = PromptOptions::default();
    assert_eq!(empty.tool_calls_setting(), None);
    assert_eq!(empty.bindings_setting(), None);
    assert!(!empty.builtin_functions_enabled());
    assert!(!empty.edit_mode_enabled());
    assert!(!empty.inline_mode_enabled());
    assert!(empty.tool_descriptors().is_empty());
    assert_eq!(empty.preamble_text(), None);
    assert!(empty.examples_list().is_empty());
    assert!(empty.tool_examples_list().is_empty());
    assert!(empty.additional_rules_list().is_empty());
    assert!(!format!("{empty:?}").is_empty());
}

#[test]
fn option_gating_resolves_defaults_and_explicit_false() {
    let library = vendored_library();

    let tools_on = generate_system_prompt(&library, &PromptOptions::default().tools(["search"]));
    for expected in [
        "Query(",
        "Mutation(",
        "@Run",
        "@Count",
        "@Set",
        "@Reset",
        "search",
        "$binding<string>",
    ] {
        assert!(
            tools_on.contains(expected),
            "tools default tool_calls/bindings on; expected {expected:?}\n--- prompt ---\n{tools_on}"
        );
    }

    let explicit_stop = generate_system_prompt(
        &library,
        &PromptOptions::default().tools(["search"]).tool_calls(false),
    );
    for forbidden in [
        "Query(",
        "Mutation(",
        "@Run",
        "@Count",
        "@Set",
        "@Reset",
        "search",
        "$binding<",
    ] {
        assert!(
            !explicit_stop.contains(forbidden),
            "explicit tool_calls(false) must suppress {forbidden:?}\n--- prompt ---\n{explicit_stop}"
        );
    }

    let tool_calls_only =
        generate_system_prompt(&library, &PromptOptions::default().tool_calls(true));
    for expected in ["Query(", "Mutation(", "@Run", "@Count", "@Set", "@Reset"] {
        assert!(tool_calls_only.contains(expected), "missing {expected:?}");
    }
    assert!(
        !tool_calls_only.contains("## Available Tools"),
        "no tools are supplied, so there is no tool list"
    );

    let bindings_off = generate_system_prompt(
        &library,
        &PromptOptions::default().tool_calls(true).bindings(false),
    );
    for forbidden in ["@Set", "@Reset", "`$name = default`", "$binding<", "@Count"] {
        if forbidden == "@Count" {
            assert!(
                bindings_off.contains("@Count"),
                "built-ins stay on when tool calls are on"
            );
        } else {
            assert!(
                !bindings_off.contains(forbidden),
                "explicit bindings(false) must suppress {forbidden:?}\n--- prompt ---\n{bindings_off}"
            );
        }
    }
    for expected in ["Query(", "Mutation(", "@Run"] {
        assert!(bindings_off.contains(expected), "missing {expected:?}");
    }

    let bindings_only = generate_system_prompt(&library, &PromptOptions::default().bindings(true));
    for expected in [
        "@Set",
        "@Reset",
        "@Count",
        "`$name = default`",
        "$binding<string>",
    ] {
        assert!(bindings_only.contains(expected), "missing {expected:?}");
    }
    for forbidden in ["Query(", "Mutation(", "@Run"] {
        assert!(
            !bindings_only.contains(forbidden),
            "bindings alone must not teach {forbidden:?}"
        );
    }

    let builtin_only =
        generate_system_prompt(&library, &PromptOptions::default().builtin_functions(true));
    assert!(builtin_only.contains("@Count"));
    for forbidden in ["Query(", "Mutation(", "@Run", "@Set", "@Reset"] {
        assert!(
            !builtin_only.contains(forbidden),
            "builtin_functions alone must not teach {forbidden:?}"
        );
    }

    let explicit_tool_off_bindings_on = generate_system_prompt(
        &library,
        &PromptOptions::default().tool_calls(false).bindings(true),
    );
    assert!(explicit_tool_off_bindings_on.contains("@Set"));
    assert!(!explicit_tool_off_bindings_on.contains("Query("));
    assert!(!explicit_tool_off_bindings_on.contains("@Run"));
}

#[test]
fn component_groups_become_titled_sections_with_notes_and_other() {
    let library = synthetic_library();
    let prompt = generate_system_prompt(&library, &PromptOptions::default());

    assert!(prompt.contains("### Layout"));
    assert!(prompt.contains("### Controls"));
    assert!(prompt.contains("### Other"));
    assert!(prompt.contains("Keep page structure in Layout components."));

    let layout = index_of(&prompt, "### Layout");
    let card = index_of(&prompt, "Card(title: string");
    let controls = index_of(&prompt, "### Controls");
    let button = index_of(&prompt, "Button(label: string");
    let selector = index_of(&prompt, "Selector(options: string[]");
    let other = index_of(&prompt, "### Other");
    let badge = index_of(&prompt, "Badge(label: string");
    assert!(layout < card && card < controls);
    assert!(controls < button && button < selector && selector < other);
    assert!(other < badge);

    assert_eq!(prompt.matches("Badge(label: string").count(), 1);
    assert_eq!(prompt.matches("Button(label: string").count(), 1);
}

#[test]
fn synthetic_library_uses_schema_wins_signatures_bindings_and_restricted_actions() {
    let library = synthetic_library();
    let prompt = generate_system_prompt(&library, &PromptOptions::default().bindings(true));

    assert!(prompt.contains(
        "Card(title: string, children?: (Card | Badge | Button | Selector)[]) — Schema card description"
    ));
    assert!(prompt.contains(
        "Button(label: string, action?: ActionExpression, share?: @CopyToClipboard | @OpenUrl) — Schema button description"
    ));
    assert!(prompt.contains(
        "Selector(options: string[], value?: $binding<string>) — Schema selector description"
    ));
    assert!(prompt.contains("Format(value: string) → string — Schema function description"));
    assert!(prompt.contains("CopyToClipboard(text: string) — Schema action description"));
    assert!(
        prompt.contains("Action props written as `@Name | @Name` accept only the listed actions.")
    );
    assert!(prompt.contains("Props typed `ActionExpression` accept any action step"));
    assert!(prompt.contains("## Actions"));
    assert!(prompt.contains("`$binding<type>`"));

    for stale in [
        "Card()",
        "Badge()",
        "Button()",
        "Selector(options: number",
        "Format()",
        "CopyToClipboard()",
        "Stored",
    ] {
        assert!(
            !prompt.contains(stale),
            "schema-derived signatures and descriptions must win over stale stored {stale:?}\n--- prompt ---\n{prompt}"
        );
    }
}

#[test]
fn signature_formatting_covers_every_prompt_type_form() {
    let library = signature_library();
    let bindings_off = generate_system_prompt(&library, &PromptOptions::default().bindings(false));
    let bindings_off_line = "Widget(name: string, active: boolean, mode?: \"compact\" | \"wide\", tags?: string[], config?: {enabled: boolean, label?: string}, choice?: string | number) — A richly typed widget";
    assert!(
        bindings_off.contains(bindings_off_line),
        "expected signature line {bindings_off_line:?}\n--- prompt ---\n{bindings_off}"
    );
    assert!(
        !bindings_off.contains("$binding"),
        "bindings(false) must not emit binding markers\n--- prompt ---\n{bindings_off}"
    );

    let bindings_on = generate_system_prompt(&library, &PromptOptions::default().bindings(true));
    let bindings_on_line = "Widget(name: $binding<string>, active: boolean, mode?: \"compact\" | \"wide\", tags?: string[], config?: {enabled: boolean, label?: string}, choice?: string | number) — A richly typed widget";
    assert!(
        bindings_on.contains(bindings_on_line),
        "expected signature line {bindings_on_line:?}\n--- prompt ---\n{bindings_on}"
    );
    assert!(
        !bindings_on.contains(bindings_off_line),
        "bindings(true) must keep binding markers"
    );
    assert!(
        !bindings_off.contains("Stored widget description")
            && !bindings_on.contains("Stored widget description"),
        "schema description wins"
    );
}

#[test]
fn bindings_gating_applies_to_component_function_and_action_signatures() {
    let library = validate(json!({
        "root": "Panel",
        "schema": {
            "properties": {
                "Panel": {"$ref": "#/$defs/Panel"}
            },
            "$defs": {
                "Panel": {
                    "type": "object",
                    "description": "Panel component",
                    "properties": {
                        "name": {"type": "string"},
                        "value": {"type": "string"}
                    },
                    "required": ["name"]
                }
            },
            "functions": {
                "Preview": {
                    "description": "Preview function",
                    "params": {
                        "type": "object",
                        "properties": {"value": {"type": "string"}},
                        "required": ["value"]
                    },
                    "returns": {"type": "string"}
                }
            },
            "actions": {
                "Save": {
                    "description": "Save action",
                    "params": {
                        "type": "object",
                        "properties": {"value": {"type": "string"}},
                        "required": ["value"]
                    }
                }
            }
        },
        "components": {
            "Panel": {
                "signature": "Panel(name: string, value: $binding<string>)",
                "description": "Stored panel description"
            }
        },
        "functions": {
            "Preview": {
                "signature": "Preview(value: $binding<string>) → string",
                "description": "Stored function description"
            }
        },
        "actions": {
            "Save": {
                "signature": "Save(value: $binding<string>)",
                "description": "Stored action description"
            }
        }
    }));

    let expected_without_bindings = [
        "Panel(name: string, value?: string) — Panel component",
        "@Preview(value: string) → string — Preview function",
        "@Save(value: string) — Save action",
    ];
    for options in [
        PromptOptions::default().bindings(false),
        PromptOptions::default().tool_calls(true).bindings(false),
        PromptOptions::default(),
    ] {
        let prompt = generate_system_prompt(&library, &options);
        assert!(
            !prompt.contains("$binding"),
            "effective bindings off must not teach binding markers\n--- prompt ---\n{prompt}"
        );
        for expected in expected_without_bindings {
            assert!(
                prompt.contains(expected),
                "missing non-binding signature {expected:?}\n--- prompt ---\n{prompt}"
            );
        }
    }

    let bindings_on = generate_system_prompt(&library, &PromptOptions::default().bindings(true));
    for expected in [
        "Panel(name: string, value?: $binding<string>) — Panel component",
        "@Preview(value: $binding<string>) → string — Preview function",
        "@Save(value: $binding<string>) — Save action",
        "$binding<type>",
    ] {
        assert!(
            bindings_on.contains(expected),
            "bindings(true) must keep {expected:?}\n--- prompt ---\n{bindings_on}"
        );
    }
}

#[test]
fn tool_descriptors_render_name_only_and_detailed_forms() {
    let library = vendored_library();
    let detailed = ToolDescriptor::new("fetch_orders")
        .description("Fetches orders")
        .input_schema(json!({
            "type": "object",
            "properties": {
                "query": {"type": "string"},
                "limit": {"type": "number"}
            },
            "required": ["query"]
        }))
        .output_schema(json!({
            "type": "object",
            "properties": {
                "total": {"type": "number"},
                "rows": {"type": "array"}
            },
            "required": ["total", "rows"]
        }))
        .annotations(json!({"readOnlyHint": true}));
    let prompt = generate_system_prompt(
        &library,
        &PromptOptions::default().tools([ToolDescriptor::from("search"), detailed]),
    );

    assert!(prompt.contains("## Available Tools"));
    assert!(prompt.contains("- search"));
    assert!(
        prompt.contains(
            "- fetch_orders(query: string, limit?: number) → {total: number, rows?: any[]}"
        ) || prompt.contains(
            "- fetch_orders(query: string, limit?: number) → {total: number, rows: any[]}"
        )
    );
    assert!(prompt.contains("Fetches orders"));
    assert!(prompt.contains("readOnlyHint"));
    assert!(prompt.contains("Query("));
    assert!(prompt.contains("Mutation("));
}

#[test]
fn preamble_examples_tool_examples_edit_inline_and_rules_render_in_order() {
    let library = vendored_library();
    let mut options = PromptOptions::default()
        .preamble("Host preamble.")
        .examples(["Example A", "Example B"])
        .tool_examples(["Tool Example A"])
        .additional_rules(["Host rule one"])
        .edit_mode(true)
        .inline_mode(true);
    options.push_additional_rule("Host rule two");

    let prompt = generate_system_prompt(&library, &options);
    assert!(prompt.starts_with("Host preamble."));
    assert!(!prompt.contains("openui-lang program only"));

    let order = [
        "Host preamble.",
        "## Syntax Rules",
        "## Component Signatures",
        "Hoisting and Streaming",
        "Example A",
        "Example B",
        "Tool Example A",
        "## Edit Mode",
        "## Inline Mode",
        "Host rule one",
        "Host rule two",
    ];
    let mut previous = 0usize;
    for needle in order {
        let position = index_of(&prompt, needle);
        assert!(
            position >= previous,
            "{needle:?} must appear after the previous section\n--- prompt ---\n{prompt}"
        );
        previous = position;
    }

    assert!(prompt.contains("## Examples"));
    assert!(prompt.contains("## Additional Rules"));
    assert!(prompt.contains("fenced code"));
    assert!(prompt.contains("openui-lang"));
    assert!(prompt.contains("text only"));
    assert!(prompt.contains("changed or new statements"));

    let base = PromptOptions::default()
        .preamble("Host preamble.")
        .tools(["search"])
        .examples(["Example A"])
        .additional_rules(["Host rule one"]);
    let mut channel = base.clone();
    channel.push_additional_rule("Channel rule");
    let base_prompt = generate_system_prompt(&library, &base);
    let channel_prompt = generate_system_prompt(&library, &channel);
    assert!(!base_prompt.contains("Channel rule"));
    for expected in [
        "Host preamble.",
        "search",
        "Example A",
        "Host rule one",
        "Channel rule",
    ] {
        assert!(
            channel_prompt.contains(expected),
            "appending a channel rule must keep host options; missing {expected:?}"
        );
    }
}

fn golden_path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(name)
}

fn read_golden(name: &str) -> String {
    let path = golden_path(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("failed to read prompt golden {}: {error}", path.display()))
}

fn synthetic_prompt_options() -> PromptOptions {
    let mut options = PromptOptions::default()
        .tool_calls(true)
        .bindings(true)
        .builtin_functions(true)
        .edit_mode(true)
        .inline_mode(true)
        .preamble("You are a studio assistant.")
        .examples(["Example: show one card with a title and a button."])
        .tool_examples(["Tool example: query fetch_orders before rendering a table."])
        .additional_rules(["Keep cards compact and scannable."])
        .tools([
            ToolDescriptor::from("search"),
            ToolDescriptor::new("fetch_orders")
                .description("Fetches orders for the signed-in customer")
                .input_schema(json!({
                    "type": "object",
                    "properties": {
                        "query": {"type": "string"},
                        "limit": {"type": "number"}
                    },
                    "required": ["query"]
                }))
                .output_schema(json!({
                    "type": "object",
                    "properties": {
                        "total": {"type": "number"},
                        "rows": {"type": "array"}
                    },
                    "required": ["total", "rows"]
                }))
                .annotations(json!({"readOnlyHint": true})),
        ]);
    options.push_additional_rule("Use concise button labels.");
    options
}

#[test]
fn goldens_match_vendored_default_and_synthetic_option_prompts() {
    let vendored = generate_system_prompt(&vendored_library(), &PromptOptions::default());
    let synthetic = generate_system_prompt(&synthetic_library(), &synthetic_prompt_options());
    assert_eq!(
        vendored,
        read_golden("vendored-library-default-prompt.txt"),
        "vendored library default prompt changed"
    );
    assert_eq!(
        synthetic,
        read_golden("synthetic-library-options-prompt.txt"),
        "synthetic library options prompt changed"
    );
}

#[test]
fn crate_root_reexports_prompt_api() {
    let library = vendored_library();
    let options = crabui::PromptOptions::default();
    let prompt = crabui::generate_system_prompt(&library, &options);
    assert_eq!(prompt, generate_system_prompt(&library, &options));
}

#[test]
fn prompts_contain_no_locale_copy() {
    let prompts = [
        generate_system_prompt(&vendored_library(), &PromptOptions::default()),
        generate_system_prompt(&synthetic_library(), &synthetic_prompt_options()),
        generate_system_prompt(&signature_library(), &PromptOptions::default()),
    ];
    for prompt in prompts {
        for character in prompt.chars() {
            assert!(
                character.is_ascii() || matches!(character, '—' | '→'),
                "unexpected non-English locale character {character:?} in prompt\n{prompt}"
            );
        }
    }
}

#[test]
fn multiline_and_control_whitespace_descriptions_stay_on_one_line() {
    let library = validate(json!({
        "root": "Card",
        "schema": {
            "properties": {
                "Card": {"$ref": "#/$defs/Card"},
                "Label": {"$ref": "#/$defs/Label"}
            },
            "$defs": {
                "Card": {
                    "type": "object",
                    "description": " Line one\nLine two\r\nLine three\tTabbed   spaced\u{2028}Separator\u{000B}Vertical ",
                    "properties": {
                        "title": {"type": "string"}
                    },
                    "required": ["title"]
                },
                "Label": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string"}
                    },
                    "required": ["text"]
                }
            },
            "functions": {
                "Format": {
                    "description": "First\nSecond\r\nThird",
                    "params": {
                        "type": "object",
                        "properties": {"value": {"type": "string"}},
                        "required": ["value"]
                    },
                    "returns": {"type": "string"}
                }
            },
            "actions": {
                "Copy": {
                    "description": "Copy\tline\nbreak",
                    "params": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                        "required": ["text"]
                    }
                }
            }
        },
        "components": {
            "Card": {"signature": "Card()", "description": "stored\nstale"},
            "Label": {"signature": "Label(text: string)", "description": "Stored\nfallback description"}
        },
        "functions": {
            "Format": {"signature": "Format()", "description": "stored\nstale"}
        },
        "actions": {
            "Copy": {"signature": "Copy()", "description": "stored\nstale"}
        }
    }));

    let prompt = generate_system_prompt(&library, &PromptOptions::default());
    let expected_lines = [
        "Card(title: string) — Line one Line two Line three Tabbed spaced Separator Vertical",
        "Label(text: string) — Stored fallback description",
        "@Format(value: string) → string — First Second Third",
        "@Copy(text: string) — Copy line break",
    ];
    for expected in expected_lines {
        assert!(
            prompt.lines().any(|line| line == expected),
            "expected one-line entry {expected:?}\n--- prompt ---\n{prompt}"
        );
    }
    for fragment in ["Line two", "Line three", "Second", "line"] {
        assert!(
            !prompt.lines().any(|line| line.trim() == fragment),
            "description fragment {fragment:?} must not appear as its own line"
        );
    }
}

#[test]
fn enum_values_containing_at_are_not_action_slots() {
    let library = validate(json!({
        "root": "Contact",
        "schema": {
            "properties": {
                "Contact": {"$ref": "#/$defs/Contact"}
            },
            "$defs": {
                "Contact": {
                    "type": "object",
                    "description": "A contact card",
                    "properties": {
                        "email": {
                            "type": "string",
                            "enum": ["person@example.com", "none"]
                        }
                    },
                    "required": ["email"]
                }
            }
        },
        "components": {
            "Contact": {
                "signature": "Contact(email: \"person@example.com\" | \"none\")",
                "description": "A contact card"
            }
        }
    }));

    let prompt = generate_system_prompt(&library, &PromptOptions::default());
    assert!(
        prompt.contains("Contact(email: \"person@example.com\" | \"none\") — A contact card"),
        "enum signature must render unchanged\n--- prompt ---\n{prompt}"
    );
    assert!(
        !prompt.contains("## Actions"),
        "an enum containing @ is not an action surface\n--- prompt ---\n{prompt}"
    );
    assert!(
        !prompt.contains("@Name | @Name") && !prompt.contains("restricted"),
        "an enum containing @ must not trigger restricted-action guidance\n--- prompt ---\n{prompt}"
    );
}

#[test]
fn action_expression_only_prop_emits_action_expression_guidance_not_restricted_guidance() {
    let library = validate(json!({
        "root": "ActionButton",
        "schema": {
            "properties": {
                "ActionButton": {"$ref": "#/$defs/ActionButton"}
            },
            "$defs": {
                "ActionButton": {
                    "type": "object",
                    "description": "An action button",
                    "properties": {
                        "label": {"type": "string"},
                        "action": {"$ref": "#/$defs/ActionExpression"}
                    },
                    "required": ["label"]
                },
                "ActionExpression": {
                    "anyOf": [
                        {
                            "type": "object",
                            "properties": {"type": {"type": "string"}},
                            "required": ["type"]
                        }
                    ]
                }
            }
        },
        "components": {
            "ActionButton": {
                "signature": "ActionButton(label: string, action?: ActionExpression)",
                "description": "An action button"
            }
        }
    }));

    let prompt = generate_system_prompt(&library, &PromptOptions::default());
    assert!(
        prompt
            .contains("ActionButton(label: string, action?: ActionExpression) — An action button"),
        "ActionExpression signature must render unchanged"
    );
    assert!(prompt.contains("## Actions"));
    assert!(
        prompt.contains("Props typed `ActionExpression` accept any action step"),
        "ActionExpression prop must emit ActionExpression guidance"
    );
    assert!(
        !prompt.contains("Action props written as `@Name | @Name`")
            && !prompt.contains("A restricted slot printed as"),
        "ActionExpression alone is not a restricted action slot\n--- prompt ---\n{prompt}"
    );
}
