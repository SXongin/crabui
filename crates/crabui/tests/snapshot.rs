//! Integrity tests for the vendored OpenUI 1.0 snapshot.

mod common;

use common::{FIXTURE_AREAS, read_text, snapshot_path};

#[test]
fn snapshot_metadata_files_are_present() {
    for file in [
        "LICENSE",
        "UPSTREAM.md",
        "README.md",
        "library.json",
        "language.md",
        "prompt.md",
        "overview.md",
    ] {
        let path = snapshot_path(file);
        assert!(
            path.is_file(),
            "missing snapshot metadata file {}",
            path.display()
        );
    }

    for area in FIXTURE_AREAS {
        let path = snapshot_path(&format!("{area}/README.md"));
        assert!(
            path.is_file(),
            "missing fixture area README {}",
            path.display()
        );
    }

    for document in ["language.md", "prompt.md", "overview.md"] {
        let text = read_text(document);
        assert!(
            text.contains("**1.0**"),
            "{document} is not pinned to OpenUI 1.0"
        );
        assert!(
            !text.contains("**1.1**"),
            "{document} must not contain OpenUI 1.1 text"
        );
    }

    let license = read_text("LICENSE");
    assert!(license.contains("MIT License"));
    assert!(license.contains("Copyright (c) 2011-2024 Thesys Inc."));

    let upstream = read_text("UPSTREAM.md");
    assert!(upstream.contains("https://github.com/thesysdev/openui"));
    assert!(upstream.contains("06ecd41"));
    assert!(upstream.contains("2026-10-14"));
    assert!(upstream.contains("MIT"));
    assert!(upstream.contains("1.1"));
}
