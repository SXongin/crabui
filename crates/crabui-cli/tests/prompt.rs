//! Process-boundary tests for the `prompt` command.

mod common;

use common::{crabui, fixture_arg};
use crabui::PromptOptions;
use crabui::prompt::ToolDescriptor;
use crabui_channel_feishu::feishu_system_prompt;
use serde_json::json;

fn prompt_stdout(args: &[&str]) -> String {
    let mut all_args = vec!["prompt"];
    all_args.extend_from_slice(args);
    let output = crabui(&all_args);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("prompt stdout must be UTF-8")
}

#[test]
fn default_prompt_prints_feishu_system_prompt_to_stdout() {
    let output = crabui(&["prompt"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(
        output.stderr.is_empty(),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected = feishu_system_prompt(&PromptOptions::default());
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    assert!(
        expected.contains("Write every statement on its own top-level line"),
        "expected Feishu rules in prompt:\n{expected}"
    );
}

#[test]
fn option_flags_map_to_prompt_options() {
    assert_eq!(
        prompt_stdout(&[]),
        feishu_system_prompt(&PromptOptions::default())
    );
    assert_eq!(
        prompt_stdout(&["--tool-calls"]),
        feishu_system_prompt(&PromptOptions::default().tool_calls(true))
    );
    assert_eq!(
        prompt_stdout(&["--no-tool-calls"]),
        feishu_system_prompt(&PromptOptions::default().tool_calls(false))
    );
    assert_eq!(
        prompt_stdout(&["--bindings"]),
        feishu_system_prompt(&PromptOptions::default().bindings(true))
    );
    assert_eq!(
        prompt_stdout(&["--no-bindings"]),
        feishu_system_prompt(&PromptOptions::default().bindings(false))
    );
    assert_eq!(
        prompt_stdout(&["--builtin-functions"]),
        feishu_system_prompt(&PromptOptions::default().builtin_functions(true))
    );
    assert_eq!(
        prompt_stdout(&["--edit-mode"]),
        feishu_system_prompt(&PromptOptions::default().edit_mode(true))
    );
    assert_eq!(
        prompt_stdout(&["--inline-mode"]),
        feishu_system_prompt(&PromptOptions::default().inline_mode(true))
    );
}

#[test]
fn prompt_help_documents_all_options() {
    let output = crabui(&["prompt", "--help"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8_lossy(&output.stdout);
    for flag in [
        "--library",
        "--tools",
        "--tool-calls",
        "--no-tool-calls",
        "--bindings",
        "--no-bindings",
        "--builtin-functions",
        "--edit-mode",
        "--inline-mode",
    ] {
        assert!(stdout.contains(flag), "help missing {flag}: {stdout}");
    }
}

#[test]
fn conflicting_paired_flags_are_usage_errors_without_stdout() {
    for (both, first, second) in [
        (
            vec!["prompt", "--tool-calls", "--no-tool-calls"],
            "--tool-calls",
            "--no-tool-calls",
        ),
        (
            vec!["prompt", "--bindings", "--no-bindings"],
            "--bindings",
            "--no-bindings",
        ),
    ] {
        let output = crabui(&both);

        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(first), "stderr was: {stderr}");
        assert!(stderr.contains(second), "stderr was: {stderr}");
        assert!(stderr.contains("Usage:"), "stderr was: {stderr}");
    }
}

#[test]
fn prompt_rejects_unknown_flags_as_usage_errors_without_stdout() {
    let output = crabui(&["prompt", "--bogus"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--bogus"), "stderr was: {stderr}");
    assert!(stderr.contains("Usage:"), "stderr was: {stderr}");
}

#[test]
fn tools_json_maps_descriptors_and_enables_feishu_tool_rules() {
    let tools = fixture_arg("tools.json");
    let output = crabui(&["prompt", "--tools", &tools]);

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected_options = PromptOptions::default().tools([
        ToolDescriptor::new("search").description("Search the catalog"),
        ToolDescriptor::new("fetch_orders")
            .description("Fetch orders")
            .input_schema(json!({
                "type": "object",
                "properties": {
                    "status": { "type": "string" }
                },
                "required": ["status"]
            }))
            .output_schema(json!({
                "type": "object",
                "properties": {
                    "orders": { "type": "array" }
                }
            }))
            .annotations(json!({ "readOnlyHint": true })),
    ]);
    let stdout = String::from_utf8(output.stdout).expect("prompt stdout must be UTF-8");
    assert_eq!(stdout, feishu_system_prompt(&expected_options));
    assert!(
        stdout.contains("## Available Tools"),
        "stdout was:\n{stdout}"
    );
    assert!(stdout.contains("- search"), "stdout was:\n{stdout}");
    assert!(
        stdout.contains("Search the catalog"),
        "stdout was:\n{stdout}"
    );
    assert!(stdout.contains("fetch_orders"), "stdout was:\n{stdout}");
    assert!(
        stdout.contains("Annotations: {\"readOnlyHint\":true}"),
        "stdout was:\n{stdout}"
    );
    assert!(
        stdout.contains(
            "Reference Query results using the exact field names from each tool's output signature"
        ),
        "stdout was:\n{stdout}"
    );
    assert!(
        stdout.contains("When a Select feeds a Mutation argument that needs an id"),
        "stdout was:\n{stdout}"
    );

    let disabled = crabui(&["prompt", "--tools", &tools, "--no-tool-calls"]);
    assert_eq!(disabled.status.code(), Some(0));
    assert!(disabled.stderr.is_empty());
    let disabled_stdout = String::from_utf8(disabled.stdout).expect("prompt stdout must be UTF-8");
    assert_eq!(
        disabled_stdout,
        feishu_system_prompt(&expected_options.clone().tool_calls(false))
    );
    assert!(!disabled_stdout.contains("## Available Tools"));
    assert!(!disabled_stdout.contains("Reference Query results"));
}

#[test]
fn option_flags_change_prompt_sections() {
    let default = prompt_stdout(&[]);
    assert!(!default.contains("## Queries and Mutations"));
    assert!(!default.contains("$name = default"));
    assert!(!default.contains("@Reset("));
    assert!(!default.contains("## Built-in Functions"));
    assert!(!default.contains("## Edit Mode"));
    assert!(!default.contains("## Inline Mode"));

    let tool_calls = prompt_stdout(&["--tool-calls"]);
    assert!(tool_calls.contains("## Queries and Mutations"));
    assert!(tool_calls.contains("@Run("));

    let bindings = prompt_stdout(&["--bindings"]);
    assert!(bindings.contains("$name = default"));
    assert!(bindings.contains("@Reset("));
    assert!(!bindings.contains("Query("));

    let builtins = prompt_stdout(&["--builtin-functions"]);
    assert!(builtins.contains("## Built-in Functions"));
    assert!(builtins.contains("@Count"));

    assert!(prompt_stdout(&["--edit-mode"]).contains("## Edit Mode"));
    assert!(prompt_stdout(&["--inline-mode"]).contains("## Inline Mode"));

    assert!(!prompt_stdout(&["--no-tool-calls"]).contains("Query("));
    assert!(!prompt_stdout(&["--tool-calls", "--no-bindings"]).contains("@Reset("));
    assert!(!prompt_stdout(&["--tool-calls", "--no-bindings"]).contains("$name = default"));
}
