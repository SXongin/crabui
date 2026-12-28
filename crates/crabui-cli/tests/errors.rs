//! Process-boundary tests for fatal input and library diagnostics.

mod common;

use common::{crabui, fixture_arg};

#[test]
fn missing_source_file_reports_compiler_style_input_error() {
    let missing = fixture_arg("does-not-exist.oui");
    let output = crabui(&["validate", &missing]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[input-error]"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains(&missing), "stderr was: {stderr}");
    assert!(
        stderr.contains("failed to read source file"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}

#[test]
fn missing_render_source_file_reports_compiler_style_input_error() {
    let missing = fixture_arg("does-not-exist.oui");
    let output = crabui(&["render", &missing]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[input-error]"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains(&missing), "stderr was: {stderr}");
    assert!(
        stderr.contains("failed to read source file"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}

#[test]
fn unreadable_render_source_directory_reports_compiler_style_input_error() {
    let directory = fixture_arg("");
    let output = crabui(&["render", &directory]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[input-error]"),
        "stderr was: {stderr}"
    );
    assert!(
        stderr.contains("failed to read source file"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}

#[test]
fn missing_library_file_reports_compiler_style_library_error() {
    let missing = fixture_arg("does-not-exist-library.json");
    let output = crabui(&["validate", &fixture_arg("valid.oui"), "--library", &missing]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[library-error]"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains(&missing), "stderr was: {stderr}");
    assert!(
        stderr.contains("failed to read library file"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}

#[test]
fn malformed_library_json_reports_invalid_json_with_location() {
    let library = fixture_arg("malformed-library.json");
    let output = crabui(&["validate", &fixture_arg("valid.oui"), "--library", &library]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[invalid-json]"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains(&library), "stderr was: {stderr}");
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}

#[test]
fn library_dash_is_a_file_path_not_stdin() {
    let output = crabui(&["validate", &fixture_arg("valid.oui"), "--library", "-"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[library-error]"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains("--> -"), "stderr was: {stderr}");
}

#[test]
fn invalid_library_reports_spec_validation_error_with_pointer_location() {
    let library = fixture_arg("invalid-library.json");
    let output = crabui(&["validate", &fixture_arg("valid.oui"), "--library", &library]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[missing-component]"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains(&library), "stderr was: {stderr}");
    assert!(stderr.contains("/root"), "stderr was: {stderr}");
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}

#[cfg(unix)]
#[test]
fn missing_non_utf8_source_file_reports_lossy_location_without_panicking() {
    use std::ffi::OsStr;

    use common::{crabui_os, non_utf8_temp_path};

    let missing = non_utf8_temp_path("missing-source", ".oui");
    let output = crabui_os(&[OsStr::new("validate"), missing.as_os_str()]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[input-error]"),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains("--> "), "stderr was: {stderr}");
    assert!(stderr.contains('\u{FFFD}'), "stderr was: {stderr}");
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}

#[test]
fn invalid_utf8_stdin_within_limit_reports_input_error() {
    use common::crabui_with_stdin_bytes;

    let output = crabui_with_stdin_bytes(&["validate", "-"], b"root = Root([])\xFF");

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "error[input-error]: failed to read source from stdin: stream did not contain valid UTF-8"
        ),
        "stderr was: {stderr}"
    );
    assert!(stderr.contains("--> <stdin>"), "stderr was: {stderr}");
    assert!(stderr.contains("hint:"), "stderr was: {stderr}");
}
