//! Integrity tests for the vendored OpenUI 1.0 snapshot.

#[allow(dead_code)]
mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use common::{
    FIXTURE_AREAS, FIXTURE_CASE_COUNT, FixtureInput, discover_area_fixture_ids,
    discover_area_fixtures, discover_fixture_ids, discover_fixtures, load_fixture, load_library,
    load_library_text, read_json, read_optional_json, read_optional_text, read_text, snapshot_dir,
    snapshot_path,
};
use serde_json::Value;

const EXPECTED_FIXTURE_IDS: [&str; FIXTURE_CASE_COUNT] = [
    // actions: 10
    "actions/001-several-actions",
    "actions/002-one-action",
    "actions/003-event-context-any-value",
    "actions/004-event-form-state-per-action",
    "actions/006-query-rerun-on-state",
    "actions/007-mutation-run",
    "actions/008-tool-not-found-stops-plan",
    "actions/009-custom-action",
    "actions/010-one-action-by-reference",
    "actions/011-action-list-is-data",
    // editing: 5
    "editing/001-replace-and-add",
    "editing/002-delete-and-gc",
    "editing/003-state-delete",
    "editing/005-fenced-patch",
    "editing/006-no-root-statement-no-gc",
    // entry: 7
    "entry/001-root-statement",
    "entry/002-first-calls-root-component",
    "entry/003-root-component-later",
    "entry/004-root-not-a-component",
    "entry/005-first-is-state-declaration",
    "entry/006-ternary-root-multiline",
    "entry/007-no-root-component-call",
    // errors: 12
    "errors/001-unknown-component-dropped",
    "errors/002-unknown-function-null",
    "errors/003-no-root-unresolved-root",
    "errors/005-shape-missing-required-metric",
    "errors/006-null-required-dropped",
    "errors/007-type-mismatch-enum",
    "errors/008-type-mismatch-bare-list",
    "errors/009-excess-args-dropped",
    "errors/010-inline-reserved-array",
    "errors/012-validate-array-elements",
    "errors/013-validate-component-slot-data",
    "errors/014-function-literal-args",
    // evaluation: 9
    "evaluation/001-kind-classify",
    "evaluation/003-ref-cycle",
    "evaluation/004-duplicate-later-wins",
    "evaluation/005-op-coerce-values",
    "evaluation/006-member-pluck-and-null",
    "evaluation/008-builtin-sort-locale",
    "evaluation/010-function-registered",
    "evaluation/011-function-null-required-arg",
    "evaluation/012-kind-query-dollar-name",
    // grammar: 7
    "grammar/003-fence-multiple-joined",
    "grammar/004-comment-strip",
    "grammar/005-lex-escapes",
    "grammar/006-lex-minus-and-skip",
    "grammar/008-expr-precedence-and-keys",
    "grammar/009-member-digits-field",
    "grammar/010-roundtrip-tree",
    // state: 5
    "state/001-store-auto-declare",
    "state/002-binding-two-way",
    "state/003-form-scope",
    "state/004-form-page-level",
    "state/005-validation-rules",
    // streaming: 4
    "streaming/001-worked-example",
    "streaming/003-multiline-ternary-across-chunks",
    "streaming/005-fence-arrives-late",
    "streaming/006-truncated-string-escape",
];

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

#[test]
fn snapshot_discovery_finds_all_59_fixture_cases() {
    assert_eq!(FIXTURE_CASE_COUNT, 59);
    assert_eq!(discover_fixture_ids(), EXPECTED_FIXTURE_IDS);

    for area in FIXTURE_AREAS {
        let expected: Vec<&str> = EXPECTED_FIXTURE_IDS
            .iter()
            .copied()
            .filter(|id| id.split_once('/').is_some_and(|(found, _)| found == area))
            .collect();
        assert_eq!(
            discover_area_fixture_ids(area),
            expected,
            "unexpected cases in fixture area {area}"
        );
        let area_ids: Vec<String> = discover_area_fixtures(area)
            .into_iter()
            .map(|case| case.id().to_owned())
            .collect();
        assert_eq!(area_ids, expected);
    }

    let fixtures = discover_fixtures();
    assert_eq!(fixtures.len(), FIXTURE_CASE_COUNT);
    for (case, expected_id) in fixtures.iter().zip(EXPECTED_FIXTURE_IDS) {
        assert_eq!(case.id(), expected_id);
        assert_eq!(case.dir(), snapshot_path(expected_id));
        assert!(
            case.dir().is_dir(),
            "fixture {} is not a directory",
            case.id()
        );
        assert_eq!(load_fixture(case.id()).id(), case.id());
    }
}

#[test]
fn snapshot_helpers_load_library_and_fixture_data() {
    let library_text = load_library_text();
    let library = load_library();
    assert!(library_text.contains("\"root\": \"Stack\""));
    assert_eq!(library["id"], "fixtures");
    assert_eq!(library["version"], "1.0.0");
    assert_eq!(library["root"], "Stack");
    assert_eq!(read_json("library.json"), library);
    assert_eq!(read_optional_text("not-a-snapshot-file"), None);
    assert_eq!(read_optional_json("not-a-snapshot-file"), None);

    let actions = load_fixture("actions/001-several-actions");
    let Some(FixtureInput::Input(input)) = actions.input() else {
        panic!("actions/001-several-actions should load input.oui");
    };
    assert!(input.starts_with("$n = 1\n"));
    assert!(input.contains("go = Button"));
    assert_eq!(actions.input_oui().as_deref(), Some(input.as_str()));
    assert_eq!(actions.chunks(), None);
    let expected = actions.expected().expect("expected.json");
    assert_eq!(expected["root"]["type"], "Stack");
    assert_eq!(expected["errors"], serde_json::json!([]));
    let interactions = actions.interactions().expect("interactions.json");
    assert_eq!(interactions["interactions"].as_array().unwrap().len(), 2);
    assert_eq!(actions.patch(), None);
    assert_eq!(actions.validation(), None);

    let action_list = load_fixture("actions/011-action-list-is-data");
    assert_eq!(action_list.interactions(), None);
    assert!(action_list.input().is_some());

    let editing = load_fixture("editing/001-replace-and-add");
    assert_eq!(
        editing.patch().as_deref(),
        Some("root = Stack([a, b, c])\na = Text(\"A2\")\nc = Text(\"C\")\n")
    );
    assert_eq!(editing.validation(), None);

    let streaming = load_fixture("streaming/001-worked-example");
    assert_eq!(streaming.input_oui(), None);
    let Some(FixtureInput::Chunks(chunks)) = streaming.input() else {
        panic!("streaming/001-worked-example should load chunks.json");
    };
    assert_eq!(chunks.len(), 4);
    assert!(chunks.iter().all(|chunk| !chunk.is_empty()));
    assert_eq!(streaming.chunks(), Some(chunks.clone()));
    assert!(
        chunks
            .concat()
            .starts_with("root = Stack([header, kpis])\n")
    );
    assert!(streaming.expected().is_some());

    let validation_case = load_fixture("state/005-validation-rules");
    assert_eq!(validation_case.input(), None);
    assert_eq!(validation_case.expected(), None);
    let validation = validation_case.validation().expect("validation.json");
    assert_eq!(validation["cases"].as_array().unwrap().len(), 19);
}

#[test]
#[should_panic(expected = "invalid fixture id")]
fn load_fixture_rejects_traversal_ids() {
    let _ = load_fixture("actions/..");
}

#[test]
fn snapshot_fixture_shapes_and_json_are_valid() {
    let mut expected_cases = 0;
    let mut input_cases = 0;
    let mut chunk_cases = 0;
    let mut editing_cases = 0;
    let mut interaction_cases = 0;
    let mut validation_cases = 0;

    for case in discover_fixtures() {
        let id = case.id();
        let (area, _) = id.split_once('/').expect("fixture id has area/case");
        let expected = case.expected();
        let validation = case.validation();
        let input = case.input_oui();
        let chunks = case.chunks();
        let patch = case.patch();
        let interactions = case.interactions();

        if let Some(validation) = validation {
            validation_cases += 1;
            assert_eq!(id, "state/005-validation-rules");
            assert!(
                expected.is_none()
                    && input.is_none()
                    && chunks.is_none()
                    && patch.is_none()
                    && interactions.is_none(),
                "{id} validation case must not carry program or interaction files"
            );
            let validation = validation
                .as_object()
                .unwrap_or_else(|| panic!("{id}/validation.json must be an object"));
            assert!(validation.contains_key("cases"), "{id} validation.json");
            let cases = validation["cases"]
                .as_array()
                .unwrap_or_else(|| panic!("{id}/validation.json cases must be an array"));
            assert!(!cases.is_empty(), "{id} validation cases must not be empty");
            for entry in cases {
                let entry = entry
                    .as_object()
                    .unwrap_or_else(|| panic!("{id} validation case must be an object"));
                assert!(
                    entry.get("rules").is_some_and(Value::is_object),
                    "{id} validation case rules"
                );
                assert!(entry.contains_key("value"), "{id} validation case value");
                assert!(
                    entry.get("valid").is_some_and(Value::is_boolean),
                    "{id} validation case valid"
                );
            }
            continue;
        }

        expected_cases += 1;
        let expected = expected.unwrap_or_else(|| panic!("{id} is missing expected.json"));
        validate_expected_shape(id, &expected);

        assert!(
            input.is_some() != chunks.is_some(),
            "{id} must have exactly one of input.oui or chunks.json"
        );
        if let Some(input) = input {
            input_cases += 1;
            assert!(!input.is_empty(), "{id} input.oui must not be empty");
        }
        if let Some(chunks) = chunks {
            chunk_cases += 1;
            assert!(!chunks.is_empty(), "{id} chunks.json must not be empty");
            assert!(
                chunks.iter().all(|chunk| !chunk.is_empty()),
                "{id} chunks must not be empty strings"
            );
            assert_eq!(area, "streaming", "{id} chunks.json is a streaming shape");
        }

        let has_patch = patch.is_some();
        if let Some(patch) = patch {
            editing_cases += 1;
            assert!(!patch.is_empty(), "{id} patch.oui must not be empty");
            assert_eq!(area, "editing", "{id} patch.oui is an editing shape");
        }
        if area == "editing" {
            assert!(has_patch, "{id} editing case is missing patch.oui");
        }

        if let Some(interactions) = interactions {
            interaction_cases += 1;
            let interactions = interactions
                .as_object()
                .unwrap_or_else(|| panic!("{id}/interactions.json must be an object"));
            assert!(
                interactions
                    .get("interactions")
                    .is_some_and(Value::is_array),
                "{id}/interactions.json interactions"
            );
            assert!(
                interactions.get("expected").is_some_and(Value::is_object),
                "{id}/interactions.json expected"
            );
        }
    }

    assert_eq!(expected_cases, 58);
    assert_eq!(input_cases, 54);
    assert_eq!(chunk_cases, 4);
    assert_eq!(editing_cases, 5);
    assert_eq!(interaction_cases, 12);
    assert_eq!(validation_cases, 1);
    assert_eq!(expected_cases + validation_cases, FIXTURE_CASE_COUNT);
}

fn validate_expected_shape(id: &str, expected: &Value) {
    let expected = expected
        .as_object()
        .unwrap_or_else(|| panic!("{id}/expected.json must be an object"));
    for key in ["root", "errors", "unresolved", "orphans", "incomplete"] {
        assert!(
            expected.contains_key(key),
            "{id} expected.json is missing {key}"
        );
    }
    for (key, value) in expected {
        assert!(
            matches!(
                key.as_str(),
                "root"
                    | "errors"
                    | "unresolved"
                    | "orphans"
                    | "incomplete"
                    | "state"
                    | "statements"
                    | "errorObjects"
            ),
            "{id} expected.json has unexpected key {key}"
        );
        match key.as_str() {
            "root" => {
                if !value.is_null() {
                    let root = value
                        .as_object()
                        .unwrap_or_else(|| panic!("{id} expected root must be an object or null"));
                    assert_eq!(root.len(), 2, "{id} expected root must hold type and props");
                    assert!(root.get("type").is_some_and(Value::is_string));
                    assert!(root.get("props").is_some_and(Value::is_object));
                }
            }
            "errors" => {
                let errors = value
                    .as_array()
                    .unwrap_or_else(|| panic!("{id} expected errors must be an array"));
                for error in errors {
                    let error = error
                        .as_object()
                        .unwrap_or_else(|| panic!("{id} expected error must be an object"));
                    assert!(
                        error.get("code").is_some_and(Value::is_string),
                        "{id} expected error code"
                    );
                    if let Some(statement_id) = error.get("statementId") {
                        assert!(statement_id.is_string(), "{id} expected error statementId");
                    }
                    assert!(
                        error.len() <= 2
                            && error
                                .keys()
                                .all(|key| key == "code" || key == "statementId"),
                        "{id} expected error has unexpected keys"
                    );
                }
            }
            "unresolved" | "orphans" => {
                let entries = value
                    .as_array()
                    .unwrap_or_else(|| panic!("{id} expected {key} must be an array"));
                assert!(
                    entries.iter().all(Value::is_string),
                    "{id} expected {key} must contain strings"
                );
            }
            "incomplete" => {
                assert!(
                    value.is_boolean(),
                    "{id} expected incomplete must be a bool"
                );
            }
            "state" => {
                assert!(value.is_object(), "{id} expected state must be an object");
            }
            "statements" => {
                let statements = value
                    .as_array()
                    .unwrap_or_else(|| panic!("{id} expected statements must be an array"));
                assert!(
                    statements.iter().all(Value::is_string),
                    "{id} expected statements must contain strings"
                );
            }
            "errorObjects" => {
                let objects = value
                    .as_array()
                    .unwrap_or_else(|| panic!("{id} expected errorObjects must be an array"));
                for object in objects {
                    assert!(
                        object.is_object(),
                        "{id} expected errorObjects entries must be objects"
                    );
                }
            }
            _ => {}
        }
    }
}

#[test]
fn every_snapshot_json_file_parses() {
    let root = snapshot_dir();
    let mut json_files = BTreeMap::new();
    collect_files(&root, &root, &mut |relative, path| {
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            json_files.insert(relative.to_owned(), path.to_owned());
        }
    });

    assert_eq!(json_files.len(), 76, "unexpected snapshot JSON file count");
    for (relative, path) in &json_files {
        let text = fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("failed to read {relative}: {error}"));
        serde_json::from_str::<Value>(&text)
            .unwrap_or_else(|error| panic!("failed to parse snapshot JSON {relative}: {error}"));
    }
    assert_eq!(read_json("library.json")["id"], "fixtures");
}

fn collect_files(root: &Path, dir: &Path, visit: &mut impl FnMut(&str, &Path)) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", dir.display()))
        .map(|entry| {
            entry
                .unwrap_or_else(|error| {
                    panic!("failed to read entry in {}: {error}", dir.display())
                })
                .path()
        })
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_files(root, &path, visit);
        } else {
            let relative = path
                .strip_prefix(root)
                .expect("snapshot path is under snapshot root")
                .to_string_lossy()
                .replace('\\', "/");
            visit(&relative, &path);
        }
    }
}

#[test]
fn vendored_library_loads_and_validates_through_library_spec_helpers() {
    let spec = common::load_library_spec();
    assert_eq!(spec.id(), Some("fixtures"));
    assert_eq!(spec.version(), Some("1.0.0"));
    assert_eq!(spec.root(), Some("Stack"));

    let validated = common::load_validated_library();
    assert_eq!(validated.id(), Some("fixtures"));
    assert_eq!(validated.version(), Some("1.0.0"));
    assert_eq!(validated.root(), Some("Stack"));
}

#[test]
fn snapshot_helpers_do_not_modify_snapshot_files() {
    let root = snapshot_dir();
    let before = snapshot_contents(&root);

    let _ = snapshot_path("library.json");
    let _ = load_library_text();
    let _ = load_library();
    let _ = common::load_library_spec();
    let _ = common::load_validated_library();
    let _ = read_json("library.json");
    let _ = read_optional_json("missing.json");
    let _ = read_optional_text("missing.txt");
    for case in discover_fixtures() {
        let _ = case.input();
        let _ = case.expected();
        let _ = case.patch();
        let _ = case.interactions();
        let _ = case.validation();
    }

    let after = snapshot_contents(&root);
    assert_eq!(before.len(), 149);
    assert_eq!(before, after, "snapshot files must remain read-only");
}

fn snapshot_contents(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut contents = BTreeMap::new();
    collect_files(root, root, &mut |relative, path| {
        let bytes =
            fs::read(path).unwrap_or_else(|error| panic!("failed to read {relative}: {error}"));
        contents.insert(relative.to_owned(), bytes);
    });
    contents
}
