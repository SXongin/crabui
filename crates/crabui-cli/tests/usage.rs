//! Process-boundary tests for CLI usage, help, and version output.

mod common;

use common::crabui;

#[test]
fn version_prints_package_version_and_exits_zero() {
    let output = crabui(&["--version"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("crabui {}", env!("CARGO_PKG_VERSION"))
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn help_describes_the_validate_and_render_subcommands() {
    let output = crabui(&["--help"]);

    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Usage: crabui"), "help was: {stdout}");
    assert!(stdout.contains("validate"), "help was: {stdout}");
    assert!(stdout.contains("render"), "help was: {stdout}");
    assert!(output.stderr.is_empty());
}

#[test]
fn render_help_describes_source_and_streaming_option() {
    let output = crabui(&["render", "--help"]);

    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Usage: crabui render"),
        "help was: {stdout}"
    );
    assert!(stdout.contains("<SOURCE>"), "help was: {stdout}");
    assert!(stdout.contains("--streaming"), "help was: {stdout}");
    assert!(!stdout.contains("--library"), "help was: {stdout}");
    assert!(output.stderr.is_empty());
}

#[test]
fn render_rejects_the_removed_library_option_as_usage_error() {
    let output = crabui(&["render", "source.oui", "--library", "library.json"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--library"), "stderr was: {stderr}");
    assert!(stderr.contains("Usage:"), "stderr was: {stderr}");
}

#[test]
fn render_without_source_is_a_usage_error() {
    let output = crabui(&["render"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Usage:"), "stderr was: {stderr}");
}

#[test]
fn validate_help_describes_source_and_library_options() {
    let output = crabui(&["validate", "--help"]);

    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Usage: crabui validate"),
        "help was: {stdout}"
    );
    assert!(stdout.contains("<SOURCE>"), "help was: {stdout}");
    assert!(stdout.contains("--library"), "help was: {stdout}");
    assert!(output.stderr.is_empty());
}

#[test]
fn missing_source_argument_is_a_usage_error() {
    let output = crabui(&["validate"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Usage:"), "stderr was: {stderr}");
}

#[test]
fn unknown_flag_is_a_usage_error() {
    let output = crabui(&["validate", "--bogus", "file.oui"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Usage:"), "stderr was: {stderr}");
}

#[test]
fn missing_flag_value_is_a_usage_error() {
    let output = crabui(&["validate", "--library"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--library"), "stderr was: {stderr}");
    assert!(stderr.contains("--help"), "stderr was: {stderr}");
}

#[test]
fn extra_source_argument_is_a_usage_error() {
    let output = crabui(&["validate", "one.oui", "two.oui"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Usage:"), "stderr was: {stderr}");
}

#[cfg(target_os = "linux")]
#[test]
fn help_fails_when_stdout_is_unwritable() {
    let stdout = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("open /dev/full for write");
    let output = std::process::Command::new(common::CRABUI_BIN)
        .arg("--help")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::from(stdout))
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("failed to spawn crabui");

    assert_eq!(output.status.code(), Some(1));
}
