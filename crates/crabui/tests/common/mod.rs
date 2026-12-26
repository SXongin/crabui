//! Shared helpers for tests that read the vendored OpenUI 1.0 snapshot.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crabui::{LibrarySpec, ValidatedLibrary};
use serde::Deserialize;
use serde_json::Value;

/// Path of the vendored OpenUI 1.0 snapshot relative to the `crabui` crate
/// manifest directory.
pub const SNAPSHOT_RELATIVE_DIR: &str = "../../tests/fixtures/openui/1.0";

/// Path of the strict xfail manifest relative to the `crabui` crate manifest
/// directory.
pub const XFAIL_MANIFEST_RELATIVE_PATH: &str = "../../tests/conformance/openui-1.0-xfail.json";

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

/// Returns the path to the checked-in strict xfail manifest.
pub fn xfail_manifest_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(XFAIL_MANIFEST_RELATIVE_PATH)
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

const REQUIRED_EXPECTED_KEYS: [&str; 5] = ["root", "errors", "unresolved", "orphans", "incomplete"];
const ALL_EXPECTED_KEYS: [&str; 8] = [
    "root",
    "errors",
    "unresolved",
    "orphans",
    "incomplete",
    "state",
    "statements",
    "errorObjects",
];
const ERROR_OBJECT_STRUCTURAL_KEYS: [&str; 5] =
    ["source", "code", "statementId", "component", "path"];

/// Compares an expected conformance result with an actual canonical result.
///
/// Returns one human-readable line per mismatch; an empty vector means the
/// results match. `root` and `incomplete` are compared exactly, `errors` as a
/// multiset where an expected entry without `statementId` matches any
/// statement id, `unresolved` and `orphans` as sets, and the optional
/// `state`, `statements`, and `errorObjects` keys when present in the expected
/// value. `errorObjects` compares only the structural keys listed by each
/// expected entry.
pub fn compare_expected_result(expected: &Value, actual: &Value) -> Vec<String> {
    let mut mismatches = Vec::new();
    let Some(expected_object) = expected.as_object() else {
        return vec![format!(
            "expected result must be a JSON object, got {expected}"
        )];
    };
    let Some(actual_object) = actual.as_object() else {
        return vec![format!("actual result must be a JSON object, got {actual}")];
    };

    for key in REQUIRED_EXPECTED_KEYS {
        if !expected_object.contains_key(key) {
            mismatches.push(format!("expected result is missing required key {key:?}"));
        }
    }
    for key in expected_object.keys() {
        if !ALL_EXPECTED_KEYS.contains(&key.as_str()) {
            mismatches.push(format!("expected result has unknown key {key:?}"));
        }
    }

    if let Some(want) = expected_object.get("root") {
        match actual_object.get("root") {
            Some(got) if got == want => {}
            Some(got) => mismatches.push(format!("root: expected {want}, got {got}")),
            None => mismatches.push(format!("root: expected {want}, got <missing>")),
        }
    }

    if let Some(want) = expected_object.get("errors") {
        compare_error_entries(want, actual_object.get("errors"), &mut mismatches);
    }

    if let Some(want) = expected_object.get("unresolved") {
        compare_string_set(
            "unresolved",
            want,
            actual_object.get("unresolved"),
            &mut mismatches,
        );
    }
    if let Some(want) = expected_object.get("orphans") {
        compare_string_set(
            "orphans",
            want,
            actual_object.get("orphans"),
            &mut mismatches,
        );
    }

    if let Some(want) = expected_object.get("incomplete") {
        if !want.is_boolean() {
            mismatches.push(format!(
                "incomplete: expected value must be a boolean, got {want}"
            ));
        } else {
            match actual_object.get("incomplete") {
                Some(got) if got == want => {}
                Some(got) => mismatches.push(format!("incomplete: expected {want}, got {got}")),
                None => mismatches.push(format!("incomplete: expected {want}, got <missing>")),
            }
        }
    }

    if let Some(want) = expected_object.get("state") {
        if !want.is_object() {
            mismatches.push(format!(
                "state: expected value must be an object, got {want}"
            ));
        } else {
            compare_exact_field("state", want, actual_object.get("state"), &mut mismatches);
        }
    }

    if let Some(want) = expected_object.get("statements") {
        if !is_string_array(want) {
            mismatches.push(format!(
                "statements: expected value must be an array of strings, got {want}"
            ));
        } else {
            compare_exact_field(
                "statements",
                want,
                actual_object.get("statements"),
                &mut mismatches,
            );
        }
    }

    if let Some(want) = expected_object.get("errorObjects") {
        compare_error_objects(want, actual_object.get("errorObjects"), &mut mismatches);
    }

    mismatches
}

fn compare_exact_field(
    label: &str,
    expected: &Value,
    actual: Option<&Value>,
    mismatches: &mut Vec<String>,
) {
    match actual {
        Some(got) if got == expected => {}
        Some(got) => mismatches.push(format!("{label}: expected {expected}, got {got}")),
        None => mismatches.push(format!("{label}: expected {expected}, got <missing>")),
    }
}

fn is_string_array(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|entries| entries.iter().all(Value::is_string))
}

fn compare_string_set(
    label: &str,
    expected: &Value,
    actual: Option<&Value>,
    mismatches: &mut Vec<String>,
) {
    let want = match string_set(expected) {
        Ok(set) => set,
        Err(message) => {
            mismatches.push(format!("{label}: expected {message}"));
            return;
        }
    };
    let Some(actual) = actual else {
        mismatches.push(format!("{label}: expected {expected}, got <missing>"));
        return;
    };
    let got = match string_set(actual) {
        Ok(set) => set,
        Err(message) => {
            mismatches.push(format!("{label}: actual {message}"));
            return;
        }
    };
    if want != got {
        mismatches.push(format!("{label}: expected {expected}, got {actual}"));
    }
}

fn string_set(value: &Value) -> Result<BTreeSet<&str>, String> {
    let Some(entries) = value.as_array() else {
        return Err(format!("value must be an array of strings, got {value}"));
    };
    let mut set = BTreeSet::new();
    for entry in entries {
        let Some(text) = entry.as_str() else {
            return Err(format!("value must contain only strings, got {value}"));
        };
        set.insert(text);
    }
    Ok(set)
}

fn object_entries<'a>(
    value: &'a Value,
    label: &str,
    side: &str,
    mismatches: &mut Vec<String>,
) -> Option<&'a [Value]> {
    let Some(entries) = value.as_array() else {
        mismatches.push(format!(
            "{label}: {side} value must be an array, got {value}"
        ));
        return None;
    };
    for (index, entry) in entries.iter().enumerate() {
        if !entry.is_object() {
            mismatches.push(format!(
                "{label}: {side} entry {index} must be an object, got {entry}"
            ));
            return None;
        }
    }
    Some(entries.as_slice())
}

fn compare_error_entries(expected: &Value, actual: Option<&Value>, mismatches: &mut Vec<String>) {
    let Some(expected_entries) = object_entries(expected, "errors", "expected", mismatches) else {
        return;
    };
    let Some(actual) = actual else {
        mismatches.push(format!("errors: expected {expected}, got <missing>"));
        return;
    };
    let Some(actual_entries) = object_entries(actual, "errors", "actual", mismatches) else {
        return;
    };
    claim_object_entries("errors", expected_entries, actual_entries, true, mismatches);
}

fn compare_error_objects(expected: &Value, actual: Option<&Value>, mismatches: &mut Vec<String>) {
    let Some(expected_entries) = object_entries(expected, "errorObjects", "expected", mismatches)
    else {
        return;
    };
    let mut invalid_expected = false;
    for (index, entry) in expected_entries.iter().enumerate() {
        let Some(object) = entry.as_object() else {
            continue;
        };
        for key in object.keys() {
            if !ERROR_OBJECT_STRUCTURAL_KEYS.contains(&key.as_str()) {
                mismatches.push(format!(
                    "errorObjects: expected entry {index} has non-structural key {key:?}"
                ));
                invalid_expected = true;
            }
        }
    }
    if invalid_expected {
        return;
    }
    let Some(actual) = actual else {
        mismatches.push(format!("errorObjects: expected {expected}, got <missing>"));
        return;
    };
    let Some(actual_entries) = object_entries(actual, "errorObjects", "actual", mismatches) else {
        return;
    };
    claim_object_entries(
        "errorObjects",
        expected_entries,
        actual_entries,
        false,
        mismatches,
    );
}

fn claim_object_entries(
    label: &str,
    expected_entries: &[Value],
    actual_entries: &[Value],
    require_all_actual_claimed: bool,
    mismatches: &mut Vec<String>,
) {
    let mut expected_order: Vec<&Value> = expected_entries.iter().collect();
    expected_order.sort_by_key(|value| std::cmp::Reverse(object_key_count(value)));
    let mut pool: Vec<&Value> = actual_entries.iter().collect();
    for expected_entry in expected_order {
        if let Some(index) = pool
            .iter()
            .position(|actual_entry| object_entry_claims(expected_entry, actual_entry))
        {
            pool.remove(index);
        } else {
            mismatches.push(format!(
                "{label}: expected {expected_entry} did not match any actual entry"
            ));
        }
    }
    if require_all_actual_claimed {
        for leftover in pool {
            mismatches.push(format!("{label}: unexpected actual entry {leftover}"));
        }
    }
}

fn object_key_count(value: &Value) -> usize {
    value.as_object().map_or(0, |object| object.len())
}

fn object_entry_claims(expected: &Value, actual: &Value) -> bool {
    let (Some(expected), Some(actual)) = (expected.as_object(), actual.as_object()) else {
        return false;
    };
    expected.iter().all(|(key, expected_value)| {
        actual
            .get(key)
            .map_or(expected_value.is_null(), |actual_value| {
                actual_value == expected_value
            })
    })
}

/// Optional issue reference attached to a strict xfail manifest entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XfailIssue {
    /// Numeric issue number, for example `37`.
    Number(u64),
    /// Text issue reference, for example `"#37"`.
    Text(String),
}

/// Raw manifest object preserving duplicate-key rejection during parsing.
struct RawXfailManifest(BTreeMap<String, Value>);

impl<'de> Deserialize<'de> for RawXfailManifest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct RawManifestVisitor;

        impl<'de> serde::de::Visitor<'de> for RawManifestVisitor {
            type Value = RawXfailManifest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a JSON object keyed by fixture id")
            }

            fn visit_map<A>(self, mut access: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut entries = BTreeMap::new();
                while let Some((id, value)) = access.next_entry::<String, Value>()? {
                    if entries.insert(id.clone(), value).is_some() {
                        return Err(serde::de::Error::custom(format!(
                            "duplicate xfail manifest fixture id {id:?}"
                        )));
                    }
                }
                Ok(RawXfailManifest(entries))
            }
        }

        deserializer.deserialize_map(RawManifestVisitor)
    }
}

/// One entry in the strict xfail manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XfailEntry {
    reason: String,
    milestone: String,
    issue: Option<XfailIssue>,
}

impl XfailEntry {
    /// Non-empty reason the fixture is expected to fail.
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Target conformance milestone for the expected failure.
    pub fn milestone(&self) -> &str {
        &self.milestone
    }

    /// Optional issue reference tracking the expected failure.
    pub fn issue(&self) -> Option<&XfailIssue> {
        self.issue.as_ref()
    }
}

/// Strict xfail manifest keyed by snapshot-relative fixture id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct XfailManifest {
    entries: BTreeMap<String, XfailEntry>,
}

impl XfailManifest {
    /// Parses a manifest from JSON text, rejecting malformed entries.
    pub fn parse(input: &str) -> Result<Self, String> {
        let mut deserializer = serde_json::Deserializer::from_str(input);
        let raw = RawXfailManifest::deserialize(&mut deserializer)
            .map_err(|error| format!("invalid xfail manifest JSON: {error}"))?;
        deserializer
            .end()
            .map_err(|error| format!("invalid xfail manifest JSON: {error}"))?;
        let mut object = serde_json::Map::new();
        for (id, entry) in raw.0 {
            object.insert(id, entry);
        }
        Self::from_value(&Value::Object(object))
    }

    /// Builds a manifest from a parsed JSON value, rejecting malformed entries.
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let Some(object) = value.as_object() else {
            return Err("xfail manifest must be a JSON object".to_owned());
        };
        let mut entries = BTreeMap::new();
        for (id, raw_entry) in object {
            if id.trim().is_empty() {
                return Err("xfail manifest fixture id must not be empty".to_owned());
            }
            let Some(entry_object) = raw_entry.as_object() else {
                return Err(format!("xfail entry for {id:?} must be a JSON object"));
            };
            for key in entry_object.keys() {
                if !matches!(key.as_str(), "reason" | "milestone" | "issue") {
                    return Err(format!("xfail entry for {id:?} has unknown field {key:?}"));
                }
            }
            let reason = required_manifest_string(id, entry_object, "reason")?;
            let milestone = required_manifest_string(id, entry_object, "milestone")?;
            let issue = match entry_object.get("issue") {
                None => None,
                Some(Value::Number(number)) => {
                    let Some(number) = number.as_u64() else {
                        return Err(format!(
                            "xfail entry for {id:?} has invalid issue number {number}"
                        ));
                    };
                    Some(XfailIssue::Number(number))
                }
                Some(Value::String(text)) => {
                    if text.trim().is_empty() {
                        return Err(format!(
                            "xfail entry for {id:?} has an empty issue reference"
                        ));
                    }
                    Some(XfailIssue::Text(text.clone()))
                }
                Some(other) => {
                    return Err(format!(
                        "xfail entry for {id:?} has invalid issue value {other}"
                    ));
                }
            };
            entries.insert(
                id.clone(),
                XfailEntry {
                    reason,
                    milestone,
                    issue,
                },
            );
        }
        Ok(Self { entries })
    }

    /// Number of manifest entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when the manifest has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Looks up a manifest entry by fixture id.
    pub fn get(&self, id: &str) -> Option<&XfailEntry> {
        self.entries.get(id)
    }

    /// Manifest fixture ids in deterministic sorted order.
    pub fn ids(&self) -> impl Iterator<Item = &str> + '_ {
        self.entries.keys().map(String::as_str)
    }

    /// Returns a manifest containing only entries whose fixture id is in `area`.
    pub fn for_area(&self, area: &str) -> Self {
        let prefix = format!("{area}/");
        let entries = self
            .entries
            .iter()
            .filter(|(id, _)| id.starts_with(&prefix))
            .map(|(id, entry)| (id.clone(), entry.clone()))
            .collect();
        Self { entries }
    }
}

fn required_manifest_string(
    id: &str,
    object: &serde_json::Map<String, Value>,
    field: &str,
) -> Result<String, String> {
    match object.get(field) {
        None => Err(format!(
            "xfail entry for {id:?} is missing required field {field:?}"
        )),
        Some(Value::String(text)) if !text.trim().is_empty() => Ok(text.clone()),
        Some(Value::String(_)) => Err(format!("xfail entry for {id:?} has empty {field}")),
        Some(other) => Err(format!(
            "xfail entry for {id:?} field {field:?} must be a string, got {other}"
        )),
    }
}

/// Outcome reported by a conformance fixture runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConformanceOutcome {
    /// The fixture matched its expected result.
    Pass,
    /// The fixture failed with one or more mismatch lines.
    Fail(Vec<String>),
}

/// Applies strict xfail accounting to one fixture outcome.
fn xfail_accounting_failures(
    id: &str,
    outcome: &ConformanceOutcome,
    manifest: &XfailManifest,
) -> Vec<String> {
    match (outcome, manifest.get(id)) {
        (ConformanceOutcome::Pass, Some(entry)) => vec![format!(
            "unexpected pass for xfailed fixture {id} (milestone {}): {}",
            entry.milestone(),
            entry.reason()
        )],
        (ConformanceOutcome::Pass, None) => Vec::new(),
        (ConformanceOutcome::Fail(_), Some(_)) => Vec::new(),
        (ConformanceOutcome::Fail(mismatches), None) => {
            let mut failures = vec![format!("{id}: failed without an xfail entry")];
            failures.extend(mismatches.iter().map(|line| format!("{id}: {line}")));
            failures
        }
    }
}

/// Runs strict xfail accounting over discovered fixtures and their outcomes.
///
/// Returns deterministic failure lines for stale manifest ids, fixtures that
/// were not visited, failing fixtures without an xfail entry, and xfailed
/// fixtures whose runner reported a pass. An empty vector means the strict
/// accounting passed.
pub fn strict_xfail_accounting(
    fixture_ids: &[String],
    outcomes: &BTreeMap<String, ConformanceOutcome>,
    manifest: &XfailManifest,
) -> Vec<String> {
    let discovered: BTreeSet<&str> = fixture_ids.iter().map(String::as_str).collect();
    let mut failures = Vec::new();

    for id in manifest.ids() {
        if !discovered.contains(id) {
            failures.push(format!(
                "stale xfail manifest id {id}: not present in the fixture snapshot"
            ));
        }
    }

    for id in fixture_ids {
        match outcomes.get(id) {
            Some(outcome) => failures.extend(xfail_accounting_failures(id, outcome, manifest)),
            None => failures.push(format!("fixture {id} was not visited")),
        }
    }

    for id in outcomes.keys() {
        if !discovered.contains(id.as_str()) {
            failures.push(format!(
                "fixture {id} was visited but is not present in the fixture snapshot"
            ));
        }
    }

    failures
}

/// Loads and strictly parses the checked-in xfail manifest.
pub fn load_xfail_manifest() -> XfailManifest {
    let path = xfail_manifest_path();
    let text = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!("failed to read xfail manifest {}: {error}", path.display())
    });
    XfailManifest::parse(&text).unwrap_or_else(|error| {
        panic!("failed to parse xfail manifest {}: {error}", path.display())
    })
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
