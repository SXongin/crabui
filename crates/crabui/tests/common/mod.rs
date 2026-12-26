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

/// Number of conformance fixture cases in the vendored OpenUI 1.0 snapshot.
pub const FIXTURE_CASE_COUNT: usize = 59;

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

/// A discovered conformance fixture case directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureCase {
    id: String,
    path: PathBuf,
}

impl FixtureCase {
    /// Fixture id relative to the snapshot root, for example
    /// `actions/001-several-actions`.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Path to the fixture case directory.
    pub fn dir(&self) -> &Path {
        &self.path
    }
}

/// Discovers fixture ids for one area, sorted by case name.
pub fn discover_area_fixture_ids(area: &str) -> Vec<String> {
    assert!(
        FIXTURE_AREAS.contains(&area),
        "unknown fixture area {area:?}; expected one of {FIXTURE_AREAS:?}"
    );
    let area_dir = snapshot_dir().join(area);
    let entries = fs::read_dir(&area_dir).unwrap_or_else(|error| {
        panic!(
            "failed to read fixture area {}: {error}",
            area_dir.display()
        )
    });
    let mut ids = Vec::new();
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| {
            panic!("failed to read entry in {}: {error}", area_dir.display())
        });
        if !entry
            .file_type()
            .unwrap_or_else(|error| {
                panic!(
                    "failed to read file type in {}: {error}",
                    area_dir.display()
                )
            })
            .is_dir()
        {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .unwrap_or_else(|name| panic!("fixture case name is not UTF-8: {name:?}"));
        ids.push(format!("{area}/{name}"));
    }
    ids.sort();
    ids
}

/// Discovers all fixture ids across the snapshot's areas, in area order.
pub fn discover_fixture_ids() -> Vec<String> {
    let mut ids = Vec::with_capacity(FIXTURE_CASE_COUNT);
    for area in FIXTURE_AREAS {
        ids.extend(discover_area_fixture_ids(area));
    }
    ids
}

/// Loads fixture cases for one area.
pub fn discover_area_fixtures(area: &str) -> Vec<FixtureCase> {
    discover_area_fixture_ids(area)
        .into_iter()
        .map(|id| load_fixture(&id))
        .collect()
}

/// Loads every fixture case in the snapshot.
pub fn discover_fixtures() -> Vec<FixtureCase> {
    discover_fixture_ids()
        .into_iter()
        .map(|id| load_fixture(&id))
        .collect()
}

/// Loads one fixture case by its snapshot-relative id.
pub fn load_fixture(id: &str) -> FixtureCase {
    let (area, name) = id
        .split_once('/')
        .unwrap_or_else(|| panic!("invalid fixture id {id:?}: expected <area>/<case>"));
    assert!(
        !name.is_empty() && !name.contains('/'),
        "invalid fixture id {id:?}: expected <area>/<case>"
    );
    assert!(
        FIXTURE_AREAS.contains(&area),
        "invalid fixture id {id:?}: unknown area {area:?}"
    );
    let path = snapshot_dir().join(area).join(name);
    assert!(
        path.is_dir(),
        "fixture case directory does not exist: {}",
        path.display()
    );
    FixtureCase {
        id: id.to_owned(),
        path,
    }
}
