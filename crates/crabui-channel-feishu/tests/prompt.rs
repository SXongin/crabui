//! Public-API tests for the Feishu system prompt.

#[allow(dead_code)]
mod common;

use common::read_golden;
use crabui_channel_feishu::{PromptOptions, ToolDescriptor, feishu_library, feishu_system_prompt};
use serde_json::json;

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

fn index_of(prompt: &str, needle: &str) -> usize {
    prompt
        .find(needle)
        .unwrap_or_else(|| panic!("prompt must contain {needle:?}\n--- prompt ---\n{prompt}"))
}

fn assert_rule(prompt: &str, rule: &str) {
    let bullet = format!("- {rule}");
    assert!(
        prompt.contains(&bullet),
        "prompt must include rule {rule:?}\n--- prompt ---\n{prompt}"
    );
}

fn tool_prompt_options() -> PromptOptions {
    PromptOptions::default().tools([ToolDescriptor::from("search")])
}

#[test]
fn feishu_prompt_default_is_deterministic_and_lists_reference_components_in_order() {
    let prompt = feishu_system_prompt(&PromptOptions::default());
    let again = feishu_system_prompt(&PromptOptions::default());
    assert_eq!(prompt, again, "prompt generation must be deterministic");

    for section in [
        "## Syntax Rules",
        "## Component Signatures",
        "## Hoisting and Streaming",
        "## Additional Rules",
    ] {
        assert!(
            prompt.contains(section),
            "missing prompt section {section:?}\n--- prompt ---\n{prompt}"
        );
    }

    let expected_lines = [
        "Header(text: string) — The card title. Shown in the card header; use once, at the top of Root.",
        "Section(text: string) — A body section. Supports Feishu markdown: **bold**, *italic*, links, lists, and code.",
        "Markdown(text: string) — Multi-line Feishu markdown (headings, lists, bold, links, code).",
        "Context(text: string) — Small, muted supporting text (timestamps, hints, captions).",
        "Field(label: string, value: string) — A key/value pair shown inside Fields.",
        "Fields(items: Field[]) — A compact key/value grid. Use for metadata, stats, or a summary.",
        "Divider() — A horizontal separator line.",
        "Quote(text: string) — An emphasized block quotation.",
        "Code(text: string, language?: string) — A fenced code block. Optional language, e.g. Code(\"npm start\", \"bash\").",
        "List(items: string[], ordered?: boolean) — A bulleted list; ordered=true for a numbered list.",
        "Table(headers: string[], rows: string[][]) — A native table. headers are column titles; rows is an array of rows of cell strings. e.g. Table([\"Task\", \"Owner\"], [[\"Login fix\", \"Ada\"]]). At most 5 tables per card.",
        "Image(url: string, alt?: string) — An image link. Feishu's img element and markdown images both require an uploaded img_key, not an arbitrary URL, so this renders a labelled markdown link instead.",
        "Chart(type: string, labels: string[], values: number[], title?: string, series?: string, xLabel?: string, yLabel?: string) — A native Feishu chart (VChart). type is \"bar\", \"line\", \"pie\", or \"area\"; labels and values are parallel arrays. At most 5 charts per card.",
        "Option(value: string, label: string) — An option inside a Select.",
        "TextInput(label: string, value: string, multiline?: boolean) — A text field bound to a $variable. Inside Form it submits with the form; standalone it submits on Enter.",
        "TextArea(label: string, value: string) — A multi-line text field bound to a $variable. Inside Form it submits with the form.",
        "NumberInput(label: string, value: number) — A numeric field bound to a $variable.",
        "Select(name: string, value: string, options: Option[]) — A single-select dropdown bound to a $variable.",
        "DatePicker(label: string, value: string) — A date picker bound to a $variable holding YYYY-MM-DD.",
        "Button(label: string, action?: any, style?: string) — A callback button. Runs its action when clicked. Optional style: \"primary\"/\"positive\" or \"danger\"/\"destructive\". Lives inside Actions.",
        "LinkButton(label: string, url: string) — A button that opens a URL. Lives inside Actions.",
        "Actions(items: (Button | LinkButton)[]) — A row of buttons (keep to 6 or fewer).",
        "Form(title: string, submit: string, fields: (TextInput | TextArea | NumberInput | Select | DatePicker)[], action?: any) — An inline form. Every field is submitted together; the callback carries action.form_value keyed by the bound $variable. e.g. Form(\"New task\", \"Create\", [TextInput(\"Title\", $title), Select(\"team\", $team, [Option(\"core\", \"Core\")])], Action([@Set($saved, \"yes\")])).",
        "Root(children: (Header | Section | Markdown | Context | Fields | Divider | Quote | Code | List | Table | Image | Chart | Actions | TextInput | TextArea | NumberInput | Select | DatePicker | Form)[]) — The top-level container. Every program must define root = Root([...]). Everything renders into ONE Feishu card that updates in place.",
    ];
    let mut previous = 0usize;
    for line in expected_lines {
        let position = index_of(&prompt, line);
        assert!(
            position >= previous,
            "component lines must follow the reference order ({line})"
        );
        previous = position;
    }

    for rule in FEISHU_RULES {
        assert_rule(&prompt, rule);
    }
    for rule in TOOL_RULES {
        assert!(
            !prompt.contains(rule),
            "tool rule must not appear without tool descriptors: {rule:?}\n--- prompt ---\n{prompt}"
        );
    }
    for forbidden in [
        "Query(",
        "Mutation(",
        "@Run",
        "## Available Tools",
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
fn feishu_prompt_preserves_caller_options_and_appends_feishu_rules() {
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
    let mut options = PromptOptions::default()
        .tools([ToolDescriptor::from("search"), detailed])
        .preamble("Host preamble.")
        .examples(["Example A", "Example B"])
        .tool_examples(["Tool Example A"])
        .edit_mode(true)
        .inline_mode(true)
        .additional_rules(["Host rule one", "Host rule two"]);
    options.push_additional_rule("Host rule three");

    let prompt = feishu_system_prompt(&options);
    assert!(prompt.starts_with("Host preamble."));
    assert!(!prompt.contains("openui-lang program only"));

    for expected in [
        "Host preamble.",
        "## Syntax Rules",
        "## Component Signatures",
        "Example A",
        "Example B",
        "Tool Example A",
        "## Edit Mode",
        "## Inline Mode",
        "Host rule one",
        "Host rule two",
        "Host rule three",
        "- search",
        "- fetch_orders(query: string, limit?: number) → {total: number, rows: any[]}",
        "Fetches orders",
        "readOnlyHint",
        "Query(",
        "Mutation(",
        "$binding<",
    ] {
        assert!(
            prompt.contains(expected),
            "caller option content {expected:?} must be preserved\n--- prompt ---\n{prompt}"
        );
    }

    let mut order = vec![
        "Host preamble.",
        "## Syntax Rules",
        "## Component Signatures",
        "Example A",
        "Example B",
        "Tool Example A",
        "## Edit Mode",
        "## Inline Mode",
        "Host rule one",
        "Host rule two",
        "Host rule three",
    ];
    order.push(FEISHU_RULES[0]);
    order.push(FEISHU_RULES[1]);
    order.push(TOOL_RULES[0]);
    order.push(TOOL_RULES[1]);
    let mut previous = 0usize;
    for needle in order {
        let position = index_of(&prompt, needle);
        assert!(
            position >= previous,
            "{needle:?} must appear after the previous prompt element\n--- prompt ---\n{prompt}"
        );
        previous = position;
    }

    for rule in FEISHU_RULES {
        assert_rule(&prompt, rule);
    }
    for rule in TOOL_RULES {
        assert_rule(&prompt, rule);
    }
}

#[test]
fn feishu_tool_rules_follow_effective_tool_descriptors_and_tool_calls_tristate() {
    let with_tools = feishu_system_prompt(&tool_prompt_options());
    for rule in TOOL_RULES {
        assert_rule(&with_tools, rule);
    }
    assert!(with_tools.contains("## Available Tools"));
    assert!(with_tools.contains("- search"));
    assert!(with_tools.contains("$binding<"));

    let with_tools_explicit_on =
        feishu_system_prompt(&tool_prompt_options().tool_calls(Some(true)));
    for rule in TOOL_RULES {
        assert_rule(&with_tools_explicit_on, rule);
    }

    let with_tools_explicit_off =
        feishu_system_prompt(&tool_prompt_options().tool_calls(Some(false)));
    for rule in TOOL_RULES {
        assert!(
            !with_tools_explicit_off.contains(rule),
            "tool_calls(false) suppresses tool guidance: {rule:?}\n--- prompt ---\n{with_tools_explicit_off}"
        );
    }
    for forbidden in [
        "## Available Tools",
        "- search",
        "Query(",
        "Mutation(",
        "@Run",
    ] {
        assert!(
            !with_tools_explicit_off.contains(forbidden),
            "tool_calls(false) must suppress {forbidden:?}\n--- prompt ---\n{with_tools_explicit_off}"
        );
    }
    for rule in FEISHU_RULES {
        assert_rule(&with_tools_explicit_off, rule);
    }

    let tool_calls_without_descriptors =
        feishu_system_prompt(&PromptOptions::default().tool_calls(Some(true)));
    assert!(tool_calls_without_descriptors.contains("Query("));
    assert!(tool_calls_without_descriptors.contains("Mutation("));
    assert!(!tool_calls_without_descriptors.contains("## Available Tools"));
    for rule in TOOL_RULES {
        assert!(
            !tool_calls_without_descriptors.contains(rule),
            "tool rules require supplied tool descriptors: {rule:?}\n--- prompt ---\n{tool_calls_without_descriptors}"
        );
    }
}

#[test]
fn feishu_prompt_goldens_match_default_and_tool_enabled_outputs() {
    let default_prompt = feishu_system_prompt(&PromptOptions::default());
    assert_eq!(
        default_prompt,
        read_golden("feishu-default-prompt.txt"),
        "Feishu default prompt changed"
    );

    let tools_prompt = feishu_system_prompt(&tool_prompt_options());
    assert_eq!(
        tools_prompt,
        read_golden("feishu-tools-prompt.txt"),
        "Feishu tool-enabled prompt changed"
    );
}

#[test]
fn feishu_prompt_and_library_contain_no_locale_or_error_copy() {
    let prompts = [
        feishu_system_prompt(&PromptOptions::default()),
        feishu_system_prompt(&tool_prompt_options()),
        feishu_system_prompt(
            &PromptOptions::default()
                .preamble("Host preamble.")
                .bindings(true)
                .edit_mode(true)
                .inline_mode(true)
                .additional_rules(["Host rule"]),
        ),
    ];
    for prompt in prompts {
        for character in prompt.chars() {
            assert!(
                character.is_ascii() || matches!(character, '—' | '→'),
                "unexpected non-English locale character {character:?} in prompt\n{prompt}"
            );
        }
        for error_copy in [
            "⚠",
            "Could not render",
            "Could not render UI",
            "OpenUI message",
            "render-error",
        ] {
            assert!(
                !prompt.contains(error_copy),
                "prompt must not contain hardcoded error copy {error_copy:?}\n{prompt}"
            );
        }
    }

    let library = feishu_library();
    for (name, entry) in library.components() {
        for text in [Some(name), Some(entry.signature()), entry.description()] {
            let Some(text) = text else { continue };
            assert!(
                text.is_ascii(),
                "component {name} text must be ASCII English: {text:?}"
            );
            assert!(
                !text.contains("Could not render") && !text.contains("OpenUI message"),
                "component {name} must not carry hardcoded error copy: {text:?}"
            );
        }
    }
}

#[test]
fn crate_root_reexports_prompt_api() {
    let _: fn(&PromptOptions) -> String = feishu_system_prompt;
    let _: fn() -> crabui_channel_feishu::LibrarySpec = feishu_library;
    let _: fn() -> crabui_channel_feishu::RuntimeProfile = crabui_channel_feishu::feishu_profile;
    let options: PromptOptions = PromptOptions::default().tools([ToolDescriptor::from("search")]);
    assert_eq!(
        crabui_channel_feishu::feishu_system_prompt(&options),
        feishu_system_prompt(&options)
    );
}
