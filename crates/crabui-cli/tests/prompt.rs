//! Process-boundary tests for the `prompt` command.

mod common;

use std::fs;

use common::{crabui, fixture, fixture_arg};
use crabui::prompt::ToolDescriptor;
use crabui::{LibrarySpec, PromptOptions, ValidatedLibrary, generate_system_prompt};
use crabui_channel_feishu::feishu_system_prompt;
use serde_json::json;

fn custom_library() -> ValidatedLibrary {
    let text = fs::read_to_string(fixture("custom-library.json")).expect("custom library fixture");
    LibrarySpec::from_json_str(&text)
        .expect("custom library must parse")
        .validate()
        .expect("custom library must validate")
}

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
fn missing_or_unreadable_tools_file_reports_compiler_style_error() {
    for path in [fixture_arg("does-not-exist-tools.json"), fixture_arg("")] {
        let output = crabui(&["prompt", "--tools", &path]);

        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("error[tools-error]"),
            "stderr was: {stderr}"
        );
        assert!(
            stderr.contains("failed to read tools file"),
            "stderr was: {stderr}"
        );
        assert!(stderr.contains(&path), "stderr was: {stderr}");
        assert!(stderr.contains("hint:"), "stderr was: {stderr}");
    }
}

#[test]
fn malformed_or_non_array_tools_json_reports_compiler_style_error() {
    for (name, fragment) in [
        ("tools-malformed.json", "failed to parse tools JSON"),
        (
            "tools-not-array.json",
            "tools JSON must be an array of objects",
        ),
    ] {
        let path = fixture_arg(name);
        let output = crabui(&["prompt", "--tools", &path]);

        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("error[tools-error]"),
            "stderr was: {stderr}"
        );
        assert!(stderr.contains(fragment), "stderr was: {stderr}");
        assert!(stderr.contains(&path), "stderr was: {stderr}");
        assert!(stderr.contains("hint:"), "stderr was: {stderr}");
    }
}

#[test]
fn tools_unknown_fields_and_wrong_types_are_rejected() {
    let unknown = fixture_arg("tools-unknown-field.json");
    let output = crabui(&["prompt", "--tools", &unknown]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[tools-error]"),
        "stderr was: {stderr}"
    );
    assert!(
        stderr.contains("unknown field `inputSchema`"),
        "stderr was: {stderr}"
    );
    assert!(
        stderr.contains(&format!("{unknown}#/0")),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");

    let wrong_type = fixture_arg("tools-wrong-type.json");
    let output = crabui(&["prompt", "--tools", &wrong_type]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[tools-error]"),
        "stderr was: {stderr}"
    );
    assert!(
        stderr.contains("field `description` must be a string"),
        "stderr was: {stderr}"
    );
    assert!(
        stderr.contains(&format!("{wrong_type}#/0")),
        "stderr was: {stderr}"
    );
}

#[test]
fn tools_null_optional_fields_are_rejected() {
    for (name, message) in [
        (
            "tools-null-description.json",
            "field `description` must be a string",
        ),
        (
            "tools-null-input-schema.json",
            "field `input_schema` must not be null",
        ),
        (
            "tools-null-output-schema.json",
            "field `output_schema` must not be null",
        ),
        (
            "tools-null-annotations.json",
            "field `annotations` must not be null",
        ),
    ] {
        let path = fixture_arg(name);
        let output = crabui(&["prompt", "--tools", &path]);

        assert_eq!(
            output.status.code(),
            Some(1),
            "{name} stderr was: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty(), "{name} wrote to stdout");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("error[tools-error]"),
            "{name} stderr was: {stderr}"
        );
        assert!(stderr.contains(message), "{name} stderr was: {stderr}");
        assert!(
            stderr.contains(&format!("{path}#/0")),
            "{name} stderr was: {stderr}"
        );
        assert!(stderr.contains("hint:"), "{name} stderr was: {stderr}");
    }
}

#[test]
fn tools_missing_name_is_rejected_with_index_location() {
    let path = fixture_arg("tools-missing-name.json");
    let output = crabui(&["prompt", "--tools", &path]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[tools-error]"),
        "stderr was: {stderr}"
    );
    assert!(
        stderr.contains("missing required field `name`"),
        "stderr was: {stderr}"
    );
    assert!(
        stderr.contains(&format!("{path}#/0")),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}

#[test]
fn custom_library_prompt_matches_core_generation_without_feishu_rules() {
    let library_path = fixture_arg("custom-library.json");
    let output = crabui(&["prompt", "--library", &library_path]);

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
    let expected = generate_system_prompt(&custom_library(), &PromptOptions::default());
    let stdout = String::from_utf8(output.stdout).expect("prompt stdout must be UTF-8");
    assert_eq!(stdout, expected);
    assert!(
        stdout.contains("Box(children: Label[])"),
        "stdout was:\n{stdout}"
    );
    assert!(
        stdout.contains("Label(text: string)"),
        "stdout was:\n{stdout}"
    );
    assert!(
        !stdout.contains("Write every statement on its own top-level line"),
        "custom library prompt must not include Feishu rules:\n{stdout}"
    );
    assert!(
        !stdout.contains("## Additional Rules"),
        "custom library prompt must not include Feishu rules:\n{stdout}"
    );
}

#[test]
fn custom_library_prompt_applies_tool_and_option_flags() {
    let library_path = fixture_arg("custom-library.json");
    let tools = fixture_arg("tools.json");
    let output = crabui(&[
        "prompt",
        "--library",
        &library_path,
        "--tools",
        &tools,
        "--tool-calls",
        "--no-bindings",
        "--builtin-functions",
        "--edit-mode",
        "--inline-mode",
    ]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let options = PromptOptions::default()
        .tool_calls(true)
        .bindings(false)
        .builtin_functions(true)
        .edit_mode(true)
        .inline_mode(true)
        .tools([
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
    let expected = generate_system_prompt(&custom_library(), &options);
    let stdout = String::from_utf8(output.stdout).expect("prompt stdout must be UTF-8");
    assert_eq!(stdout, expected);
    assert!(
        stdout.contains("## Available Tools"),
        "stdout was:\n{stdout}"
    );
    assert!(stdout.contains("## Edit Mode"), "stdout was:\n{stdout}");
    assert!(stdout.contains("## Inline Mode"), "stdout was:\n{stdout}");
    assert!(
        !stdout.contains("Write every statement on its own top-level line"),
        "custom library prompt must not include Feishu rules:\n{stdout}"
    );
    assert!(
        !stdout.contains("Reference Query results using the exact field names"),
        "custom library prompt must not include Feishu tool rules:\n{stdout}"
    );
}

#[test]
fn missing_or_unreadable_custom_library_reports_compiler_style_error() {
    for path in [
        fixture_arg("does-not-exist-library.json"),
        fixture_arg(""),
        "-".to_owned(),
    ] {
        let output = crabui(&["prompt", "--library", &path]);

        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("error[library-error]"),
            "stderr was: {stderr}"
        );
        assert!(
            stderr.contains("failed to read library file"),
            "stderr was: {stderr}"
        );
        assert!(stderr.contains(&path), "stderr was: {stderr}");
        assert!(stderr.contains("hint:"), "stderr was: {stderr}");
    }
}

#[test]
fn malformed_custom_library_reports_invalid_json_with_location() {
    let path = fixture_arg("malformed-library.json");
    let output = crabui(&["prompt", "--library", &path]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[invalid-json]"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains(&path), "stderr was: {stderr}");
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}

#[test]
fn invalid_custom_library_reports_spec_error_with_pointer_location() {
    let path = fixture_arg("invalid-library.json");
    let output = crabui(&["prompt", "--library", &path]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[missing-component]"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains(&path), "stderr was: {stderr}");
    assert!(stderr.contains("/root"), "stderr was: {stderr}");
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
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

#[cfg(unix)]
#[test]
fn prompt_accepts_non_utf8_tools_path() {
    use std::ffi::OsStr;

    use common::{crabui_os, non_utf8_temp_path};

    let tools = non_utf8_temp_path("prompt-tools", ".json");
    let contents = fs::read(fixture("tools.json")).expect("tools fixture");
    fs::write(&tools, contents).expect("write temporary tools file");
    let output = crabui_os(&[
        OsStr::new("prompt"),
        OsStr::new("--tools"),
        tools.as_os_str(),
    ]);
    fs::remove_file(&tools).expect("remove temporary tools file");

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let expected = crabui(&["prompt", "--tools", &fixture_arg("tools.json")]);
    assert_eq!(output.stdout, expected.stdout);
}

#[cfg(unix)]
#[test]
fn prompt_accepts_non_utf8_library_path() {
    use std::ffi::OsStr;

    use common::{crabui_os, non_utf8_temp_path};

    let library = non_utf8_temp_path("prompt-library", ".json");
    let contents = fs::read(fixture("custom-library.json")).expect("custom library fixture");
    fs::write(&library, contents).expect("write temporary library file");
    let output = crabui_os(&[
        OsStr::new("prompt"),
        OsStr::new("--library"),
        library.as_os_str(),
    ]);
    fs::remove_file(&library).expect("remove temporary library file");

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let expected = crabui(&["prompt", "--library", &fixture_arg("custom-library.json")]);
    assert_eq!(output.stdout, expected.stdout);
}
