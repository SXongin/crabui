//! Integrity tests for the vendored OpenUI 1.0 snapshot.

mod common;

use common::{
    FIXTURE_AREAS, FIXTURE_CASE_COUNT, discover_area_fixture_ids, discover_area_fixtures,
    discover_fixture_ids, discover_fixtures, load_fixture, read_text, snapshot_path,
};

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
