//! Shared helpers for tests that read the vendored OpenUI 1.0 snapshot.

use std::fs;
use std::path::{Path, PathBuf};

use crabui::{LibrarySpec, ValidatedLibrary};
use serde_json::Value;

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

/// Reads an optional snapshot-relative UTF-8 text file.
pub fn read_optional_text(relative: &str) -> Option<String> {
    let path = snapshot_path(relative);
    match fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            panic!("failed to read snapshot file {}: {error}", path.display())
        }
    }
}

/// Reads and parses a required snapshot-relative JSON file.
pub fn read_json(relative: &str) -> Value {
    let text = read_text(relative);
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("failed to parse snapshot JSON {relative}: {error}"))
}

/// Reads and parses an optional snapshot-relative JSON file.
pub fn read_optional_json(relative: &str) -> Option<Value> {
    let text = read_optional_text(relative)?;
    Some(
        serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("failed to parse snapshot JSON {relative}: {error}")),
    )
}

/// Reads the shared snapshot `library.json` as raw JSON.
pub fn load_library() -> Value {
    read_json("library.json")
}

/// Reads the shared snapshot `library.json` as raw text.
pub fn load_library_text() -> String {
    read_text("library.json")
}

/// Parses the shared snapshot `library.json` into a lossless `LibrarySpec`.
pub fn load_library_spec() -> LibrarySpec {
    let text = load_library_text();
    LibrarySpec::from_json_str(&text)
        .unwrap_or_else(|errors| panic!("failed to parse vendored library.json: {errors}"))
}

/// Loads and validates the shared snapshot `library.json`.
pub fn load_validated_library() -> ValidatedLibrary {
    load_library_spec()
        .validate()
        .unwrap_or_else(|errors| panic!("failed to validate vendored library.json: {errors}"))
}

/// A conformance fixture case directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureCase {
    id: String,
    path: PathBuf,
}

/// The program source loaded for a conformance fixture case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FixtureInput {
    /// The one-shot program from `input.oui`.
    Input(String),
    /// The ordered stream chunks from `chunks.json`.
    Chunks(Vec<String>),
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

    fn file_path(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    fn optional_text(&self, name: &str) -> Option<String> {
        let path = self.file_path(name);
        match fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => panic!("failed to read fixture file {}/{}: {error}", self.id, name),
        }
    }

    fn optional_json(&self, name: &str) -> Option<Value> {
        let text = self.optional_text(name)?;
        Some(serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!("failed to parse fixture JSON {}/{}: {error}", self.id, name)
        }))
    }

    /// Loads `input.oui` as raw text, when present.
    pub fn input_oui(&self) -> Option<String> {
        self.optional_text("input.oui")
    }

    /// Loads `chunks.json` as ordered strings, when present.
    pub fn chunks(&self) -> Option<Vec<String>> {
        let value = self.optional_json("chunks.json")?;
        let array = value.as_array().unwrap_or_else(|| {
            panic!(
                "fixture {}/chunks.json must be a JSON array of strings",
                self.id
            )
        });
        Some(
            array
                .iter()
                .map(|chunk| {
                    chunk.as_str().map_or_else(
                        || panic!("fixture {}/chunks.json must contain only strings", self.id),
                        ToOwned::to_owned,
                    )
                })
                .collect(),
        )
    }

    /// Loads the case program from `input.oui` or `chunks.json`, when present.
    pub fn input(&self) -> Option<FixtureInput> {
        match (self.input_oui(), self.chunks()) {
            (None, None) => None,
            (Some(input), None) => Some(FixtureInput::Input(input)),
            (None, Some(chunks)) => Some(FixtureInput::Chunks(chunks)),
            (Some(_), Some(_)) => panic!("fixture {} has both input.oui and chunks.json", self.id),
        }
    }

    /// Loads `expected.json` as raw JSON, when present.
    pub fn expected(&self) -> Option<Value> {
        self.optional_json("expected.json")
    }

    /// Loads `patch.oui` as raw text, when present.
    pub fn patch(&self) -> Option<String> {
        self.optional_text("patch.oui")
    }

    /// Loads `interactions.json` as raw JSON, when present.
    pub fn interactions(&self) -> Option<Value> {
        self.optional_json("interactions.json")
    }

    /// Loads `validation.json` as raw JSON, when present.
    pub fn validation(&self) -> Option<Value> {
        self.optional_json("validation.json")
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
        !name.is_empty() && !name.contains('/') && name != "." && name != "..",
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
