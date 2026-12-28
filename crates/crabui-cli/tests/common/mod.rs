//! Shared helpers for spawning the real `crabui` binary in integration tests.

#![allow(dead_code, reason = "shared across crate integration test binaries")]

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// Absolute path to the built `crabui` binary under test.
pub const CRABUI_BIN: &str = env!("CARGO_BIN_EXE_crabui");

/// Runs `crabui` with the supplied arguments and no stdin.
pub fn crabui(args: &[&str]) -> Output {
    let args: Vec<&OsStr> = args.iter().copied().map(OsStr::new).collect();
    crabui_os(&args)
}

/// Runs `crabui` with the supplied OS arguments and no stdin.
pub fn crabui_os(args: &[&OsStr]) -> Output {
    Command::new(CRABUI_BIN)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("failed to spawn crabui")
}

/// Returns a unique temporary path for a test file.
///
/// Callers are responsible for removing any file they create at this path.
pub fn temp_path(label: &str, extension: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock must be after the Unix epoch")
        .as_nanos();
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = format!(
        "crabui-cli-{label}-{}-{nanos}-{sequence}{extension}",
        std::process::id()
    );
    std::env::temp_dir().join(name)
}

/// Returns a unique temporary path whose file name contains a non-UTF-8 byte.
///
/// Callers are responsible for removing any file they create at this path.
#[cfg(unix)]
pub fn non_utf8_temp_path(label: &str, extension: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock must be after the Unix epoch")
        .as_nanos();
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut name = format!(
        "crabui-cli-{label}-{}-{nanos}-{sequence}",
        std::process::id()
    )
    .into_bytes();
    name.push(0xFF);
    name.extend_from_slice(extension.as_bytes());
    std::env::temp_dir().join(OsString::from_vec(name))
}

/// Runs `crabui` with the supplied arguments and piped stdin.
pub fn crabui_with_stdin(args: &[&str], stdin: &str) -> Output {
    crabui_with_stdin_bytes(args, stdin.as_bytes())
}

/// Runs `crabui` with the supplied arguments and raw stdin bytes.
///
/// A child that stops reading oversized stdin after its limit may close the
/// pipe early, so a broken pipe while writing is expected and ignored.
pub fn crabui_with_stdin_bytes(args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(CRABUI_BIN)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn crabui");
    let write_result = child.stdin.take().expect("child stdin").write_all(stdin);
    if let Err(error) = write_result {
        if error.kind() != std::io::ErrorKind::BrokenPipe {
            panic!("failed to write stdin: {error}");
        }
    }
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
