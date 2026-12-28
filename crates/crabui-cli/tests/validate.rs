//! Process-boundary tests for the `validate` command.

mod common;

use std::fs;

use common::{crabui, crabui_with_stdin, fixture, fixture_arg, stdout_json};
use serde_json::json;

#[test]
fn validates_valid_feishu_program_from_file() {
    let source = fixture_arg("valid.oui");
    let output = crabui(&["validate", &source]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(
        stdout_json(&output),
        json!({
            "valid": true,
            "diagnostics": [],
            "unresolved": [],
            "orphans": [],
            "incomplete": false
        })
    );
}

#[test]
fn repeated_validations_produce_identical_output() {
    let source = fixture_arg("valid.oui");
    let first = crabui(&["validate", &source]);
    let second = crabui(&["validate", &source]);

    assert_eq!(first.stdout, second.stdout);
}

#[test]
fn stdin_and_file_inputs_produce_identical_reports() {
    let source_path = fixture("valid.oui");
    let source = fs::read_to_string(&source_path).expect("fixture source");
    let from_file = crabui(&["validate", &fixture_arg("valid.oui")]);
    let from_stdin = crabui_with_stdin(&["validate", "-"], &source);

    assert_eq!(from_stdin.status.code(), Some(0));
    assert!(from_stdin.stderr.is_empty());
    assert_eq!(from_stdin.stdout, from_file.stdout);
}

#[test]
fn invalid_program_reports_error_diagnostics_and_exits_one() {
    let output = crabui(&["validate", &fixture_arg("invalid.oui")]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let report = stdout_json(&output);
    assert_eq!(report["valid"], false);
    let diagnostics = report["diagnostics"].as_array().expect("diagnostics array");
    assert!(!diagnostics.is_empty());
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic["code"] == "unknown-component"),
        "diagnostics were: {diagnostics:?}"
    );
    assert_eq!(report["unresolved"], json!([]));
    assert_eq!(report["orphans"], json!([]));
    assert_eq!(report["incomplete"], false);
}

#[test]
fn warning_only_diagnostics_still_validate() {
    let output = crabui(&["validate", &fixture_arg("warning-only.oui")]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let report = stdout_json(&output);
    assert_eq!(report["valid"], true);
    let diagnostics = report["diagnostics"].as_array().expect("diagnostics array");
    assert!(!diagnostics.is_empty());
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic["severity"] == "warning"),
        "diagnostics were: {diagnostics:?}"
    );
}

#[test]
fn unresolved_reference_makes_report_invalid() {
    let output = crabui(&["validate", &fixture_arg("unresolved.oui")]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let report = stdout_json(&output);
    assert_eq!(report["valid"], false);
    assert_eq!(report["unresolved"], json!(["body"]));
    assert_eq!(report["orphans"], json!([]));
    assert_eq!(report["incomplete"], false);
}

#[test]
fn orphan_statement_makes_report_invalid() {
    let output = crabui(&["validate", &fixture_arg("orphan.oui")]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let report = stdout_json(&output);
    assert_eq!(report["valid"], false);
    assert_eq!(report["unresolved"], json!([]));
    assert_eq!(report["orphans"], json!(["extra"]));
    assert_eq!(report["incomplete"], false);
}

#[test]
fn incomplete_program_makes_report_invalid() {
    let output = crabui(&["validate", &fixture_arg("incomplete.oui")]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let report = stdout_json(&output);
    assert_eq!(report["valid"], false);
    assert_eq!(report["incomplete"], true);
}

#[test]
fn custom_library_validates_a_matching_program() {
    let library = fixture_arg("custom-library.json");
    let output = crabui(&[
        "validate",
        &fixture_arg("custom-valid.oui"),
        "--library",
        &library,
    ]);

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(
        stdout_json(&output),
        json!({
            "valid": true,
            "diagnostics": [],
            "unresolved": [],
            "orphans": [],
            "incomplete": false
        })
    );
}

#[test]
fn custom_library_rejects_components_outside_its_spec() {
    let library = fixture_arg("custom-library.json");
    let output = crabui(&[
        "validate",
        &fixture_arg("custom-invalid.oui"),
        "--library",
        &library,
    ]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let report = stdout_json(&output);
    assert_eq!(report["valid"], false);
    assert!(
        report["diagnostics"]
            .as_array()
            .expect("diagnostics array")
            .iter()
            .any(|diagnostic| diagnostic["code"] == "unknown-component"
                && diagnostic["component"] == "Section"),
        "report was: {report}"
    );
}

#[cfg(unix)]
#[test]
fn validate_accepts_non_utf8_source_path() {
    use std::ffi::OsStr;

    use common::{crabui_os, non_utf8_temp_path};

    let path = non_utf8_temp_path("validate-source", ".oui");
    let source = fs::read(fixture("valid.oui")).expect("fixture source");
    fs::write(&path, source).expect("write temporary source file");
    let output = crabui_os(&[OsStr::new("validate"), path.as_os_str()]);
    fs::remove_file(&path).expect("remove temporary source file");

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    assert_eq!(stdout_json(&output)["valid"], json!(true));
}

#[cfg(unix)]
#[test]
fn validate_accepts_non_utf8_library_path() {
    use std::ffi::OsStr;

    use common::{crabui_os, non_utf8_temp_path};

    let library = non_utf8_temp_path("validate-library", ".json");
    let contents = fs::read(fixture("custom-library.json")).expect("library fixture");
    fs::write(&library, contents).expect("write temporary library file");
    let source = fixture("custom-valid.oui");
    let output = crabui_os(&[
        OsStr::new("validate"),
        source.as_os_str(),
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
    assert_eq!(stdout_json(&output)["valid"], json!(true));
}

const OVERSIZED_SOURCE_BYTES: usize = 300 * 1024;
const SOURCE_LIMIT_DIAGNOSTIC: &str = "source exceeds limit of 262144 bytes";

fn oversized_source() -> String {
    " ".repeat(OVERSIZED_SOURCE_BYTES)
}

fn assert_limit_report(output: &std::process::Output) {
    assert_eq!(output.status.code(), Some(1));
    assert!(
        output.stderr.is_empty(),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        stdout_json(output),
        json!({
            "valid": false,
            "diagnostics": [{
                "source": "parser",
                "code": "limit-exceeded",
                "message": SOURCE_LIMIT_DIAGNOSTIC
            }],
            "unresolved": [],
            "orphans": [],
            "incomplete": false
        })
    );
}

#[test]
fn oversized_stdin_stops_reading_at_the_source_limit() {
    let mut stdin = vec![b' '; OVERSIZED_SOURCE_BYTES];
    stdin.push(0xFF);
    let output = common::crabui_with_stdin_bytes(&["validate", "-"], &stdin);

    assert_limit_report(&output);
}

#[test]
fn oversized_source_file_stops_reading_at_the_source_limit() {
    let path = common::temp_path("validate-oversized", ".oui");
    let mut source = vec![b' '; OVERSIZED_SOURCE_BYTES];
    source.push(0xFF);
    fs::write(&path, source).expect("write oversized source");
    let output = common::crabui_os(&[std::ffi::OsStr::new("validate"), path.as_os_str()]);
    fs::remove_file(&path).expect("remove temporary source file");

    assert_limit_report(&output);
}

#[test]
fn oversized_stdin_reports_limit_diagnostic() {
    let output = crabui_with_stdin(&["validate", "-"], &oversized_source());

    assert_limit_report(&output);
}

#[test]
fn oversized_source_file_reports_limit_diagnostic() {
    let path = common::temp_path("validate-oversized", ".oui");
    fs::write(&path, oversized_source()).expect("write oversized source");
    let output = common::crabui_os(&[std::ffi::OsStr::new("validate"), path.as_os_str()]);
    fs::remove_file(&path).expect("remove temporary source file");

    assert_limit_report(&output);
}

#[test]
fn oversized_stdin_with_split_codepoint_at_limit_reports_limit_diagnostic() {
    let source = format!("{}€", " ".repeat(256 * 1024));
    let output = crabui_with_stdin(&["validate", "-"], &source);

    assert_limit_report(&output);
}
