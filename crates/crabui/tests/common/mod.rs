//! Shared helpers for tests that read the vendored OpenUI 1.0 snapshot.

use std::fs;
use std::path::{Path, PathBuf};

/// Path of the snapshot relative to the `crabui` crate manifest directory.
pub const SNAPSHOT_RELATIVE_DIR: &str = "../../tests/fixtures/openui/1.0";

/// Fixture areas in the vendored OpenUI 1.0 snapshot, in upstream README order.
pub const FIXTURE_AREAS: [&str; 8] = [
    "actions",
    "editing",
    "entry",
    "errors",
    "evaluation",
    "grammar",
    "state",
    "streaming",
];

/// Returns the path to the vendored OpenUI 1.0 snapshot root.
pub fn snapshot_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(SNAPSHOT_RELATIVE_DIR)
}

/// Joins a snapshot-relative path to the snapshot root.
pub fn snapshot_path(relative: &str) -> PathBuf {
    snapshot_dir().join(relative)
}

/// Reads a required snapshot-relative UTF-8 text file.
pub fn read_text(relative: &str) -> String {
    let path = snapshot_path(relative);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("failed to read snapshot file {}: {error}", path.display()))
}
