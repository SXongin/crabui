//! Shared helpers for spawning the real `crabui` binary in integration tests.

#![allow(dead_code, reason = "shared across crate integration test binaries")]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// Absolute path to the built `crabui` binary under test.
pub const CRABUI_BIN: &str = env!("CARGO_BIN_EXE_crabui");

/// Runs `crabui` with the supplied arguments and no stdin.
pub fn crabui(args: &[&str]) -> Output {
    Command::new(CRABUI_BIN)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("failed to spawn crabui")
}

/// Runs `crabui` with the supplied arguments and piped stdin.
pub fn crabui_with_stdin(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(CRABUI_BIN)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn crabui");
    child
        .stdin
        .take()
        .expect("child stdin")
        .write_all(stdin.as_bytes())
        .expect("failed to write stdin");
    child.wait_with_output().expect("failed to wait for crabui")
}

/// Returns the absolute path of a checked-in fixture file.
pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Returns a fixture path as a UTF-8 string slice.
pub fn fixture_arg(name: &str) -> String {
    fixture(name)
        .to_str()
        .expect("fixture path must be UTF-8")
        .to_owned()
}

/// Parses stdout as a JSON value, failing with the raw output on error.
pub fn stdout_json(output: &Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout was not valid JSON: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}
