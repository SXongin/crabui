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
fn help_describes_the_validate_subcommand() {
    let output = crabui(&["--help"]);

    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Usage: crabui"), "help was: {stdout}");
    assert!(stdout.contains("validate"), "help was: {stdout}");
    assert!(output.stderr.is_empty());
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
