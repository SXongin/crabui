//! Shared helpers for the Feishu channel integration tests.

use std::path::{Path, PathBuf};

/// Returns the path of a checked-in golden file under `tests/golden/`.
pub fn golden_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(name)
}

/// Reads a checked-in golden file, panicking with its path on failure.
pub fn read_golden(name: &str) -> String {
    let path = golden_path(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("failed to read golden {}: {error}", path.display()))
}
