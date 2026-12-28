//! Process-boundary tests for the `render` command.

mod common;

use std::fs;

use common::{crabui, crabui_with_stdin, fixture, fixture_arg, stdout_json};
use crabui_channel_feishu::{FeishuCard, validate_feishu};
use serde_json::{Value, json};

fn assert_valid_feishu_card(card: &Value) {
    assert_eq!(card["schema"], json!("2.0"));
    let card = FeishuCard::from_json(card.clone());
    validate_feishu(&card).expect("rendered card must pass validate_feishu");
}

#[test]
fn ready_render_prints_valid_feishu_card_json() {
    let output = crabui(&["render", &fixture_arg("valid.oui")]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let card = stdout_json(&output);
    assert_valid_feishu_card(&card);
    assert_eq!(card["header"]["title"]["content"], json!("Weekly Summary"));
    assert_eq!(
        card["body"]["elements"],
        json!([
            {
                "tag": "markdown",
                "content": "All systems operational."
            }
        ])
    );
}

#[test]
fn streaming_render_emits_preview_distinct_from_ready() {
    // While a re-emitted root statement is still incomplete, the streaming
    // preview keeps the last completed root; Ready implicitly closes the tail.
    let source = "root = Root([Section(\"A\")])\nroot = Root([Section(\"B\")";
    let ready = crabui_with_stdin(&["render", "-"], source);
    let streaming = crabui_with_stdin(&["render", "--streaming", "-"], source);

    assert_eq!(streaming.status.code(), Some(0));
    assert!(
        streaming.stderr.is_empty(),
        "stderr was: {}",
        String::from_utf8_lossy(&streaming.stderr)
    );
    let card = stdout_json(&streaming);
    assert_valid_feishu_card(&card);
    assert_eq!(
        card["body"]["elements"],
        json!([
            {
                "tag": "markdown",
                "content": "A"
            }
        ])
    );
    assert_eq!(
        stdout_json(&ready)["body"]["elements"],
        json!([
            {
                "tag": "markdown",
                "content": "B"
            }
        ])
    );
    assert_ne!(streaming.stdout, ready.stdout);
}

#[test]
fn error_diagnostics_emit_card_and_stderr_and_exit_one() {
    let output = crabui(&["render", &fixture_arg("invalid.oui")]);

    assert_eq!(output.status.code(), Some(1));
    let card = stdout_json(&output);
    assert_valid_feishu_card(&card);
    assert_eq!(
        card["body"]["elements"],
        json!([{ "tag": "markdown", "content": "…" }])
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[unknown-component]:"),
        "stderr was: {stderr}"
    );
    assert!(
        stderr.contains("--> statement root"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}

#[test]
fn warning_only_diagnostics_emit_warning_stderr_and_exit_zero() {
    let output = crabui(&["render", &fixture_arg("warning-only.oui")]);

    assert_eq!(output.status.code(), Some(0));
    let card = stdout_json(&output);
    assert_valid_feishu_card(&card);
    assert_eq!(
        card["body"]["elements"],
        json!([
            {
                "tag": "markdown",
                "content": "Warning only"
            }
        ])
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("warning[no-root]:"), "stderr was: {stderr}");
}

#[test]
fn render_reads_source_from_stdin_identically_to_a_file() {
    let source_path = fixture("valid.oui");
    let source = fs::read_to_string(&source_path).expect("fixture source");
    let from_file = crabui(&["render", &fixture_arg("valid.oui")]);
    let from_stdin = crabui_with_stdin(&["render", "-"], &source);

    assert_eq!(from_stdin.status.code(), Some(0));
    assert!(from_stdin.stderr.is_empty());
    assert_valid_feishu_card(&stdout_json(&from_stdin));
    assert_eq!(from_stdin.stdout, from_file.stdout);
}

#[cfg(unix)]
#[test]
fn render_accepts_non_utf8_source_path() {
    use std::ffi::OsStr;

    use common::{crabui_os, non_utf8_temp_path};

    let path = non_utf8_temp_path("render-source", ".oui");
    let source = fs::read(fixture("valid.oui")).expect("fixture source");
    fs::write(&path, source).expect("write temporary source file");
    let output = crabui_os(&[OsStr::new("render"), path.as_os_str()]);
    fs::remove_file(&path).expect("remove temporary source file");

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert_valid_feishu_card(&stdout_json(&output));
}

#[cfg(target_os = "linux")]
#[test]
fn warning_only_render_fails_when_stderr_is_unwritable() {
    let stderr = fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("open /dev/full for write");
    let output = std::process::Command::new(common::CRABUI_BIN)
        .args(["render", &fixture_arg("warning-only.oui")])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::from(stderr))
        .output()
        .expect("failed to spawn crabui");

    assert_eq!(output.status.code(), Some(1));
    assert_valid_feishu_card(&stdout_json(&output));
}

const OVERSIZED_SOURCE_BYTES: usize = 300 * 1024;
const SOURCE_LIMIT_DIAGNOSTIC: &str = "source exceeds limit of 262144 bytes";

fn oversized_source() -> String {
    " ".repeat(OVERSIZED_SOURCE_BYTES)
}

fn assert_limit_render(output: &std::process::Output) {
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("error[limit-exceeded]: {SOURCE_LIMIT_DIAGNOSTIC}\n")
    );
    let card = stdout_json(output);
    assert_valid_feishu_card(&card);
    assert_eq!(
        card,
        json!({
            "schema": "2.0",
            "config": {"update_multi": true},
            "body": {"elements": [{"tag": "markdown", "content": "…"}]}
        })
    );
}

#[test]
fn oversized_stdin_render_emits_fallback_card_and_reports_limit_diagnostic() {
    let output = crabui_with_stdin(&["render", "-"], &oversized_source());

    assert_limit_render(&output);
}

#[test]
fn oversized_source_file_render_emits_fallback_card_and_reports_limit_diagnostic() {
    let path = common::temp_path("render-oversized", ".oui");
    fs::write(&path, oversized_source()).expect("write oversized source");
    let output = common::crabui_os(&[std::ffi::OsStr::new("render"), path.as_os_str()]);
    fs::remove_file(&path).expect("remove temporary source file");

    assert_limit_render(&output);
}

#[test]
fn oversized_streaming_render_emits_fallback_card_and_reports_limit_diagnostic() {
    let stdin = crabui_with_stdin(&["render", "--streaming", "-"], &oversized_source());
    assert_limit_render(&stdin);

    let path = common::temp_path("render-streaming-oversized", ".oui");
    fs::write(&path, oversized_source()).expect("write oversized source");
    let file = common::crabui_os(&[
        std::ffi::OsStr::new("render"),
        std::ffi::OsStr::new("--streaming"),
        path.as_os_str(),
    ]);
    fs::remove_file(&path).expect("remove temporary source file");
    assert_limit_render(&file);
}
