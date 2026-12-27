//! Strict OpenUI 1.0 conformance harness skeleton and expected-result checks.

#[allow(dead_code)]
mod common;

use std::collections::BTreeMap;

use common::{
    ConformanceOutcome, FIXTURE_CASE_COUNT, FixtureCase, FixtureInput, XfailIssue, XfailManifest,
    compare_expected_result, discover_area_fixture_ids, discover_fixture_ids, discover_fixtures,
    load_validated_library, load_xfail_manifest, strict_xfail_accounting,
};
use std::collections::VecDeque;

use crabui::diagnostics::codes;
use crabui::parser::{
    ComponentInstance, CustomFunctionError, CustomFunctions, Node, ProgramSnapshot, StreamParser,
    merge_statements, parse, parse_with, parse_with_functions,
};
use crabui::serialize::serialize;
use crabui::validation::validate_value;
use crabui::value::Value as OpenValue;
use crabui::{
    Command, DiagnosticSource, HostEffect, HostEvent, HostEventKind, Limits, PersistedMessageState,
    Runtime, RuntimeConfig, RuntimeMode, RuntimeProfile, Session, ToolCatalog, ToolOutcome,
    ValidatedLibrary,
};
use serde_json::{Map, Value, json};

fn expected_base() -> Value {
    json!({
        "root": {
            "type": "Stack",
            "props": {"children": [{"type": "Text", "props": {"text": "A"}}]}
        },
        "errors": [],
        "unresolved": [],
        "orphans": [],
        "incomplete": false
    })
}

#[test]
fn xfail_manifest_parser_accepts_required_fields_and_optional_issue() {
    let manifest = XfailManifest::parse(
        r##"{
            "actions/001-several-actions": {
                "reason": "runner unimplemented",
                "milestone": "P1",
                "issue": 37
            },
            "streaming/001-worked-example": {
                "reason": "streaming runner unimplemented",
                "milestone": "P1",
                "issue": "#37"
            },
            "state/005-validation-rules": {
                "reason": "validation runner unimplemented",
                "milestone": "P1"
            }
        }"##,
    )
    .expect("valid manifest");

    assert_eq!(manifest.len(), 3);
    assert!(!manifest.is_empty());
    assert_eq!(
        manifest.ids().collect::<Vec<_>>(),
        vec![
            "actions/001-several-actions",
            "state/005-validation-rules",
            "streaming/001-worked-example"
        ]
    );

    let actions = manifest
        .get("actions/001-several-actions")
        .expect("actions entry");
    assert_eq!(actions.reason(), "runner unimplemented");
    assert_eq!(actions.milestone(), "P1");
    assert_eq!(actions.issue(), Some(&XfailIssue::Number(37)));

    let streaming = manifest
        .get("streaming/001-worked-example")
        .expect("streaming entry");
    assert_eq!(streaming.issue(), Some(&XfailIssue::Text("#37".to_owned())));

    let validation = manifest
        .get("state/005-validation-rules")
        .expect("validation entry");
    assert_eq!(validation.issue(), None);
}

#[test]
fn xfail_manifest_parser_rejects_unknown_empty_and_malformed_entries() {
    let invalid_cases = [
        (
            "unknown entry field",
            r#"{"actions/001-several-actions":{"reason":"r","milestone":"P1","owner":"agent"}}"#,
        ),
        (
            "missing reason",
            r#"{"actions/001-several-actions":{"milestone":"P1"}}"#,
        ),
        (
            "empty reason",
            r#"{"actions/001-several-actions":{"reason":"","milestone":"P1"}}"#,
        ),
        (
            "whitespace reason",
            r#"{"actions/001-several-actions":{"reason":"   ","milestone":"P1"}}"#,
        ),
        (
            "non-string reason",
            r#"{"actions/001-several-actions":{"reason":1,"milestone":"P1"}}"#,
        ),
        (
            "missing milestone",
            r#"{"actions/001-several-actions":{"reason":"r"}}"#,
        ),
        (
            "empty milestone",
            r#"{"actions/001-several-actions":{"reason":"r","milestone":""}}"#,
        ),
        (
            "whitespace milestone",
            r#"{"actions/001-several-actions":{"reason":"r","milestone":"  "}}"#,
        ),
        (
            "non-string milestone",
            r#"{"actions/001-several-actions":{"reason":"r","milestone":1}}"#,
        ),
        (
            "empty issue string",
            r#"{"actions/001-several-actions":{"reason":"r","milestone":"P1","issue":"  "}}"#,
        ),
        (
            "negative issue number",
            r#"{"actions/001-several-actions":{"reason":"r","milestone":"P1","issue":-1}}"#,
        ),
        (
            "fractional issue number",
            r#"{"actions/001-several-actions":{"reason":"r","milestone":"P1","issue":1.5}}"#,
        ),
        (
            "null issue",
            r#"{"actions/001-several-actions":{"reason":"r","milestone":"P1","issue":null}}"#,
        ),
        (
            "entry is not an object",
            r#"{"actions/001-several-actions":"unimplemented"}"#,
        ),
        (
            "duplicate fixture id",
            r#"{
                "actions/001-several-actions": {"reason": "r", "milestone": "P1"},
                "actions/001-several-actions": {"reason": "again", "milestone": "P1"}
            }"#,
        ),
        ("malformed JSON", "{"),
        ("top-level array", "[]"),
    ];

    for (label, input) in invalid_cases {
        assert!(
            XfailManifest::parse(input).is_err(),
            "{label} must be rejected: {input}"
        );
    }

    let empty_id = r#"{"":{"reason":"r","milestone":"P1"}}"#;
    assert!(
        XfailManifest::parse(empty_id).is_err(),
        "empty fixture id must be rejected"
    );
}

#[test]
fn xfail_manifest_lists_only_discovered_vendored_fixtures_at_p1() {
    let manifest = load_xfail_manifest();
    let expected_ids = discover_fixture_ids();
    assert_eq!(expected_ids.len(), FIXTURE_CASE_COUNT);
    for id in manifest.ids() {
        assert!(
            expected_ids.iter().any(|expected| expected == id),
            "stale xfail manifest id {id}"
        );
        let entry = manifest
            .get(id)
            .unwrap_or_else(|| panic!("xfail manifest is missing {id}"));
        assert_eq!(entry.milestone(), "P1", "{id}");
        assert!(!entry.reason().trim().is_empty(), "{id}");
    }
}

#[test]
fn strict_xfail_accounting_accepts_matching_xfail_and_passing_fixtures() {
    let manifest = load_xfail_manifest();
    let ids = discover_fixture_ids();
    let outcomes: BTreeMap<String, ConformanceOutcome> = ids
        .iter()
        .map(|id| {
            let outcome = if manifest.get(id).is_some() {
                ConformanceOutcome::Fail(vec![format!("unimplemented runner for {id}")])
            } else {
                ConformanceOutcome::Pass
            };
            (id.clone(), outcome)
        })
        .collect();
    let failures = strict_xfail_accounting(&ids, &outcomes, &manifest);
    assert!(failures.is_empty(), "unexpected failures: {failures:#?}");
}

#[test]
fn strict_xfail_accounting_rejects_stale_unvisited_and_unexpected_pass() {
    let ids = vec!["actions/001-several-actions".to_owned()];
    let failing = BTreeMap::from([(
        "actions/001-several-actions".to_owned(),
        ConformanceOutcome::Fail(vec!["mismatch".to_owned()]),
    )]);
    let passing = BTreeMap::from([(
        "actions/001-several-actions".to_owned(),
        ConformanceOutcome::Pass,
    )]);

    let manifest = XfailManifest::parse(
        r#"{
            "actions/001-several-actions": {"reason": "r", "milestone": "P1"},
            "actions/999-stale": {"reason": "r", "milestone": "P1"}
        }"#,
    )
    .expect("stale manifest");
    let failures = strict_xfail_accounting(&ids, &failing, &manifest);
    assert!(
        failures
            .iter()
            .any(|line| line.contains("stale xfail manifest id actions/999-stale")),
        "stale manifest id must fail: {failures:#?}"
    );

    let manifest =
        XfailManifest::parse(r#"{"actions/001-several-actions":{"reason":"r","milestone":"P1"}}"#)
            .expect("one-entry manifest");
    let failures = strict_xfail_accounting(&ids, &BTreeMap::new(), &manifest);
    assert!(
        failures
            .iter()
            .any(|line| line.contains("fixture actions/001-several-actions was not visited")),
        "unvisited fixture must fail: {failures:#?}"
    );

    let failures = strict_xfail_accounting(&ids, &passing, &manifest);
    assert!(
        failures.iter().any(|line| line.contains("unexpected pass")),
        "xfailed fixture that passes must fail: {failures:#?}"
    );

    let failures = strict_xfail_accounting(&ids, &failing, &XfailManifest::default());
    assert!(
        failures
            .iter()
            .any(|line| line.contains("failed without an xfail entry")),
        "failing fixture without xfail must fail: {failures:#?}"
    );

    let failures = strict_xfail_accounting(&ids, &passing, &XfailManifest::default());
    assert!(
        failures.is_empty(),
        "passing fixture without xfail is allowed: {failures:#?}"
    );
}

#[test]
fn expected_comparison_accepts_matching_result_and_all_optional_fields() {
    let mut expected = expected_base();
    expected["errors"] = json!([
        {"code": "no-root"},
        {"code": "unknown-component", "statementId": "chart"}
    ]);
    expected["unresolved"] = json!(["main", "footer"]);
    expected["orphans"] = json!(["other"]);
    expected["state"] = json!({"$n": 5, "$title": "A"});
    expected["statements"] = json!(["root", "a"]);
    expected["errorObjects"] = json!([
        {
            "source": "parser",
            "code": "missing-required",
            "statementId": "chart",
            "component": "Metric",
            "path": "/value"
        }
    ]);

    let mut actual = expected.clone();
    // Errors are a multiset, an expected entry without statementId matches
    // any statement id, and unresolved/orphans are sets.
    actual["errors"] = json!([
        {"code": "unknown-component", "statementId": "chart"},
        {"code": "no-root", "statementId": "body"}
    ]);
    actual["unresolved"] = json!(["footer", "main", "main"]);
    actual["orphans"] = json!(["other", "other"]);
    // Error objects only compare their listed structural fields.
    actual["errorObjects"] = json!([
        {
            "source": "parser",
            "code": "missing-required",
            "statementId": "chart",
            "component": "Metric",
            "path": "/value",
            "message": "Metric is missing required prop value",
            "hint": "pass value",
            "severity": "warning"
        }
    ]);

    assert_eq!(
        compare_expected_result(&expected, &actual),
        Vec::<String>::new()
    );
}

#[test]
fn expected_comparison_enforces_errors_as_multisets_with_wildcard_statement_ids() {
    let expected = json!({
        "errors": [
            {"code": "missing-required"},
            {"code": "missing-required", "statementId": "chart"}
        ]
    });
    let actual = json!({
        "errors": [
            {"code": "missing-required", "statementId": "other"},
            {"code": "missing-required", "statementId": "chart"}
        ]
    });
    let mut base = expected_base();
    base["errors"] = expected["errors"].clone();
    let mut actual_result = expected_base();
    actual_result["errors"] = actual["errors"].clone();
    assert_eq!(
        compare_expected_result(&base, &actual_result),
        Vec::<String>::new(),
        "exact statementId claims first and wildcard matches any remaining error"
    );

    let mut exact_expected = expected_base();
    exact_expected["errors"] = json!([
        {"code": "missing-required", "statementId": "chart"}
    ]);
    let mut wrong_id = expected_base();
    wrong_id["errors"] = json!([
        {"code": "missing-required", "statementId": "alert"}
    ]);
    let mismatches = compare_expected_result(&exact_expected, &wrong_id);
    assert!(
        mismatches.iter().any(|line| line.contains("errors:")),
        "exact statementId must not match a different statement: {mismatches:?}"
    );

    let mut duplicate_expected = expected_base();
    duplicate_expected["errors"] = json!([
        {"code": "unknown-component"},
        {"code": "unknown-component"}
    ]);
    let mut one_actual = expected_base();
    one_actual["errors"] = json!([{"code": "unknown-component", "statementId": "chart"}]);
    let mismatches = compare_expected_result(&duplicate_expected, &one_actual);
    assert!(
        mismatches.iter().any(|line| line.contains("errors:")),
        "errors are a multiset and must not reuse an actual entry: {mismatches:?}"
    );

    let mut extra_actual = expected_base();
    extra_actual["errors"] = json!([
        {"code": "unknown-component", "statementId": "chart"},
        {"code": "no-root"}
    ]);
    let mismatches = compare_expected_result(&duplicate_expected, &extra_actual);
    assert!(
        mismatches.iter().any(|line| line.contains("errors:")),
        "extra actual errors must be reported: {mismatches:?}"
    );
}

#[test]
fn expected_comparison_compares_exact_root_state_statements_and_incomplete() {
    let expected = expected_base();
    let mut actual = expected.clone();
    actual["root"]["type"] = json!("Card");
    assert!(
        compare_expected_result(&expected, &actual)
            .iter()
            .any(|line| line.starts_with("root:"))
    );

    let mut actual = expected.clone();
    actual["incomplete"] = json!(true);
    assert!(
        compare_expected_result(&expected, &actual)
            .iter()
            .any(|line| line.starts_with("incomplete:"))
    );

    let mut with_optional = expected.clone();
    with_optional["state"] = json!({"$n": 1});
    let mut actual = expected.clone();
    actual["state"] = json!({"$n": 2});
    assert!(
        compare_expected_result(&with_optional, &actual)
            .iter()
            .any(|line| line.starts_with("state:"))
    );
    // Optional keys in expected are compared only when present in expected.
    let mut actual = expected.clone();
    actual["state"] = json!({"$ignored": true});
    assert_eq!(
        compare_expected_result(&expected, &actual),
        Vec::<String>::new()
    );

    let mut with_statements = expected.clone();
    with_statements["statements"] = json!(["root", "a"]);
    let mut actual = expected.clone();
    actual["statements"] = json!(["a", "root"]);
    assert!(
        compare_expected_result(&with_statements, &actual)
            .iter()
            .any(|line| line.starts_with("statements:"))
    );
}

#[test]
fn expected_comparison_compares_unresolved_and_orphans_as_sets() {
    let mut expected = expected_base();
    expected["unresolved"] = json!(["a", "b"]);
    expected["orphans"] = json!(["c"]);
    let mut actual = expected.clone();
    actual["unresolved"] = json!(["b", "a", "a"]);
    actual["orphans"] = json!(["c", "c"]);
    assert_eq!(
        compare_expected_result(&expected, &actual),
        Vec::<String>::new()
    );

    actual["unresolved"] = json!(["a", "c"]);
    assert!(
        compare_expected_result(&expected, &actual)
            .iter()
            .any(|line| line.starts_with("unresolved:"))
    );

    actual["unresolved"] = json!(["a", "b"]);
    actual["orphans"] = json!([]);
    assert!(
        compare_expected_result(&expected, &actual)
            .iter()
            .any(|line| line.starts_with("orphans:"))
    );
}

#[test]
fn expected_comparison_checks_error_objects_on_listed_structural_fields() {
    let mut expected = expected_base();
    expected["errorObjects"] = json!([
        {
            "source": "parser",
            "code": "missing-required",
            "statementId": "chart",
            "component": "Metric",
            "path": "/value"
        }
    ]);
    let mut actual = expected.clone();
    actual["errorObjects"] = json!([
        {
            "source": "parser",
            "code": "missing-required",
            "statementId": "chart",
            "component": "Metric",
            "path": "/value",
            "message": "ignored",
            "hint": "ignored"
        }
    ]);
    assert_eq!(
        compare_expected_result(&expected, &actual),
        Vec::<String>::new()
    );

    actual["errorObjects"][0]["path"] = json!("/other");
    let mismatches = compare_expected_result(&expected, &actual);
    assert!(
        mismatches
            .iter()
            .any(|line| line.starts_with("errorObjects:")),
        "structural field mismatch must be reported: {mismatches:?}"
    );

    let mut subset_expected = expected_base();
    subset_expected["errorObjects"] = json!([
        {"source": "parser", "code": "missing-required"}
    ]);
    let mut subset_actual = expected.clone();
    subset_actual["errorObjects"] = json!([
        {
            "source": "parser",
            "code": "missing-required",
            "statementId": "other",
            "component": "Tag",
            "path": "/different",
            "message": "ignored"
        }
    ]);
    assert_eq!(
        compare_expected_result(&subset_expected, &subset_actual),
        Vec::<String>::new(),
        "only the structural keys listed in expected are compared"
    );
}

#[test]
fn expected_comparison_distinguishes_null_error_object_fields_from_omitted_fields() {
    let mut null_path_expected = expected_base();
    null_path_expected["errorObjects"] = json!([
        {"source": "parser", "code": "missing-required", "path": null}
    ]);
    let mut omitted_path_actual = expected_base();
    omitted_path_actual["errorObjects"] = json!([
        {"source": "parser", "code": "missing-required"}
    ]);
    let mismatches = compare_expected_result(&null_path_expected, &omitted_path_actual);
    assert!(
        mismatches
            .iter()
            .any(|line| line.starts_with("errorObjects:")),
        "explicit null path must not match an omitted actual path: {mismatches:?}"
    );

    let mut explicit_null_actual = expected_base();
    explicit_null_actual["errorObjects"] = json!([
        {"source": "parser", "code": "missing-required", "path": null}
    ]);
    assert_eq!(
        compare_expected_result(&null_path_expected, &explicit_null_actual),
        Vec::<String>::new(),
        "explicit null path must match an explicit null actual path"
    );

    let mut omitted_path_expected = expected_base();
    omitted_path_expected["errorObjects"] = json!([
        {"source": "parser", "code": "missing-required"}
    ]);
    let mut null_path_actual = expected_base();
    null_path_actual["errorObjects"] = json!([
        {"source": "parser", "code": "missing-required", "path": null}
    ]);
    assert_eq!(
        compare_expected_result(&omitted_path_expected, &null_path_actual),
        Vec::<String>::new(),
        "an omitted expected key is not compared"
    );
}

fn run_validation_fixture(case: &FixtureCase) -> Option<ConformanceOutcome> {
    let validation = case.validation()?;
    let object = validation
        .as_object()
        .unwrap_or_else(|| panic!("fixture {}/validation.json must be an object", case.id()));
    let cases = object
        .get("cases")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!(
                "fixture {}/validation.json must contain a cases array",
                case.id()
            )
        });
    let limits = Limits::default();
    let mut mismatches = Vec::new();
    for (index, entry) in cases.iter().enumerate() {
        let entry_object = entry.as_object().unwrap_or_else(|| {
            panic!(
                "fixture {}/validation.json case {index} must be an object",
                case.id()
            )
        });
        let rules_json = entry_object.get("rules").unwrap_or_else(|| {
            panic!(
                "fixture {}/validation.json case {index} is missing rules",
                case.id()
            )
        });
        let value_json = entry_object.get("value").unwrap_or_else(|| {
            panic!(
                "fixture {}/validation.json case {index} is missing value",
                case.id()
            )
        });
        let expected_valid = entry_object
            .get("valid")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| {
                panic!(
                    "fixture {}/validation.json case {index} has no boolean valid field",
                    case.id()
                )
            });
        let rules = OpenValue::try_from(rules_json).unwrap_or_else(|error| {
            panic!(
                "fixture {}/validation.json case {index} rules are not an OpenUI value: {error}",
                case.id()
            )
        });
        let value = OpenValue::try_from(value_json).unwrap_or_else(|error| {
            panic!(
                "fixture {}/validation.json case {index} value is not an OpenUI value: {error}",
                case.id()
            )
        });
        let result = validate_value(&value, &rules, &limits);
        if result.is_valid() != expected_valid {
            mismatches.push(format!(
                "validation case {index} (rules {rules_json}, value {value_json}): expected valid={expected_valid}, got {result:?}"
            ));
        }
    }
    Some(if mismatches.is_empty() {
        ConformanceOutcome::Pass
    } else {
        ConformanceOutcome::Fail(mismatches)
    })
}

fn program_summary(snapshot: &ProgramSnapshot) -> Value {
    let root = snapshot
        .evaluated_tree()
        .root()
        .map(node_to_json)
        .unwrap_or(Value::Null);
    let errors: Vec<Value> = snapshot
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            let mut entry = serde_json::Map::new();
            entry.insert("code".to_owned(), json!(diagnostic.code()));
            if let Some(statement_id) = diagnostic.statement_id() {
                entry.insert("statementId".to_owned(), json!(statement_id));
            }
            Value::Object(entry)
        })
        .collect();
    let error_objects: Vec<Value> = snapshot
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            let mut entry = serde_json::Map::new();
            entry.insert(
                "source".to_owned(),
                json!(match diagnostic.source() {
                    DiagnosticSource::Parser => "parser",
                    DiagnosticSource::Runtime => "runtime",
                    DiagnosticSource::Query => "query",
                    DiagnosticSource::Mutation => "mutation",
                }),
            );
            entry.insert("code".to_owned(), json!(diagnostic.code()));
            if let Some(statement_id) = diagnostic.statement_id() {
                entry.insert("statementId".to_owned(), json!(statement_id));
            }
            if let Some(component) = diagnostic.component() {
                entry.insert("component".to_owned(), json!(component));
            }
            if let Some(path) = diagnostic.path() {
                entry.insert("path".to_owned(), json!(path));
            }
            Value::Object(entry)
        })
        .collect();
    let statements: Vec<Value> = snapshot
        .statements()
        .iter()
        .map(|statement| json!(statement.name()))
        .collect();
    json!({
        "root": root,
        "errors": errors,
        "unresolved": snapshot.unresolved(),
        "orphans": snapshot.orphans(),
        "incomplete": snapshot.is_incomplete(),
        "state": Value::Object(snapshot.state_defaults().to_json()),
        "statements": statements,
        "errorObjects": error_objects,
    })
}

fn node_to_json(node: &Node) -> Value {
    match node {
        Node::Value(value) => value.to_json(),
        Node::Component(component) => component_to_json(component),
        Node::Binding(binding) => json!({"$binding": binding.name()}),
        Node::Action(action) => json!({
            "actions": action
                .calls()
                .iter()
                .map(|call| json!({
                    "action": call.name(),
                    "args": call.args().iter().map(node_to_json).collect::<Vec<_>>(),
                }))
                .collect::<Vec<_>>(),
        }),
        Node::Array(items) => Value::Array(items.iter().map(node_to_json).collect()),
        Node::Object(entries) => {
            let mut object = serde_json::Map::new();
            for (key, value) in entries {
                object.insert(key.clone(), node_to_json(value));
            }
            Value::Object(object)
        }
        other => panic!("unsupported evaluated node: {other:?}"),
    }
}

fn component_to_json(component: &ComponentInstance) -> Value {
    let mut props = serde_json::Map::new();
    for prop in component.props() {
        if matches!(prop.value(), Node::Value(OpenValue::Null)) {
            continue;
        }
        props.insert(prop.name().to_owned(), node_to_json(prop.value()));
    }
    json!({
        "type": component.component(),
        "props": Value::Object(props),
    })
}

fn merged_statement_names(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in source.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let bytes = line.as_bytes();
        let Some(first) = bytes.first() else {
            continue;
        };
        if !(first.is_ascii_alphabetic() || *first == b'_' || *first == b'$') {
            continue;
        }
        let mut end = 1usize;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            end += 1;
        }
        let rest = line[end..].trim_start_matches([' ', '\t']);
        if rest.starts_with('=') && !rest.starts_with("==") {
            names.push(line[..end].to_owned());
        }
    }
    names
}

fn fixture_functions() -> CustomFunctions {
    let mut functions = CustomFunctions::new();
    functions.insert("Upper", |args: &[OpenValue]| match args {
        [OpenValue::String(text)] => Ok(OpenValue::String(text.to_uppercase())),
        _ => Err(CustomFunctionError::new(
            "Upper expects one string argument",
        )),
    });
    functions
}

fn streaming_mismatches(
    case: &FixtureCase,
    chunks: &[String],
    expected: &Value,
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
) -> Vec<String> {
    let joined = chunks.join("");
    let mut mismatches = Vec::new();
    let mut stream = StreamParser::with_functions(library, functions);
    let mut snapshots = Vec::with_capacity(chunks.len());
    let mut prefix = String::new();
    for (index, chunk) in chunks.iter().enumerate() {
        prefix.push_str(chunk);
        let snapshot = stream.push(chunk);
        if snapshot
            .program()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::PARSE_EXCEPTION)
        {
            mismatches.push(format!(
                "streamed preview after chunk {} contains parse-exception for {}",
                index + 1,
                case.id()
            ));
        }
        let mut fresh = StreamParser::with_functions(library, functions);
        let fresh_snapshot = fresh.push(&prefix);
        if snapshot != fresh_snapshot {
            mismatches.push(format!(
                "streamed preview after chunk {} is not chunk-split invariant for {}",
                index + 1,
                case.id()
            ));
        }
        snapshots.push(snapshot);
    }
    if let Some(last_preview) = snapshots.last() {
        let preview_actual = program_summary(last_preview.program());
        for mismatch in compare_expected_result(expected, &preview_actual) {
            mismatches.push(format!("streamed final preview: {mismatch}"));
        }
    }

    let streamed = stream.finish();
    if streamed
        .diagnostics()
        .iter()
        .any(|diagnostic| diagnostic.code() == codes::PARSE_EXCEPTION)
    {
        mismatches.push(format!(
            "streamed finish contains parse-exception for {}",
            case.id()
        ));
    }
    let streamed_actual = program_summary(&streamed);
    for mismatch in compare_expected_result(expected, &streamed_actual) {
        mismatches.push(format!("streamed finish: {mismatch}"));
    }

    let batch = parse_with_functions(&joined, library, functions);
    let batch_actual = program_summary(&batch);
    for mismatch in compare_expected_result(expected, &batch_actual) {
        mismatches.push(format!("batch parse: {mismatch}"));
    }
    if case.id().contains("roundtrip") {
        mismatches.extend(roundtrip_mismatches(
            case, &streamed, library, functions, "streamed",
        ));
        mismatches.extend(roundtrip_mismatches(
            case, &batch, library, functions, "batch",
        ));
    }
    mismatches
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum InteractionStep {
    Click(String),
    Type { id: String, text: String },
    Tool { name: String, result: OpenValue },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordedToolCall {
    tool: String,
    args: crabui::Object,
}

fn parse_interaction_fixture(case: &FixtureCase, fixture: &Value) -> (Vec<InteractionStep>, Value) {
    let object = fixture.as_object().unwrap_or_else(|| {
        panic!(
            "fixture {}/interactions.json must be a JSON object",
            case.id()
        )
    });
    let entries = object
        .get("interactions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!(
                "fixture {}/interactions.json must contain an interactions array",
                case.id()
            )
        });
    let expected = object.get("expected").cloned().unwrap_or_else(|| {
        panic!(
            "fixture {}/interactions.json is missing expected",
            case.id()
        )
    });
    let mut steps = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let step_object = entry.as_object().unwrap_or_else(|| {
            panic!(
                "fixture {}/interactions.json interaction {index} must be an object",
                case.id()
            )
        });
        let step = if step_object.contains_key("click") {
            assert_eq!(
                step_object.len(),
                1,
                "fixture {}/interactions.json click {index} must have only click",
                case.id()
            );
            let id = step_object["click"].as_str().unwrap_or_else(|| {
                panic!(
                    "fixture {}/interactions.json click {index} must be a string",
                    case.id()
                )
            });
            InteractionStep::Click(id.to_owned())
        } else if step_object.contains_key("type") {
            assert_eq!(
                step_object.len(),
                1,
                "fixture {}/interactions.json type {index} must have only type",
                case.id()
            );
            let pair = step_object["type"].as_array().unwrap_or_else(|| {
                panic!(
                    "fixture {}/interactions.json type {index} must be an array",
                    case.id()
                )
            });
            assert_eq!(
                pair.len(),
                2,
                "fixture {}/interactions.json type {index} must have id and text",
                case.id()
            );
            let id = pair[0].as_str().unwrap_or_else(|| {
                panic!(
                    "fixture {}/interactions.json type {index} id must be a string",
                    case.id()
                )
            });
            let text = pair[1].as_str().unwrap_or_else(|| {
                panic!(
                    "fixture {}/interactions.json type {index} text must be a string",
                    case.id()
                )
            });
            InteractionStep::Type {
                id: id.to_owned(),
                text: text.to_owned(),
            }
        } else if step_object.contains_key("tool") {
            assert_eq!(
                step_object.len(),
                2,
                "fixture {}/interactions.json tool {index} must have tool and result",
                case.id()
            );
            let name = step_object["tool"].as_str().unwrap_or_else(|| {
                panic!(
                    "fixture {}/interactions.json tool {index} name must be a string",
                    case.id()
                )
            });
            let result = step_object.get("result").unwrap_or_else(|| {
                panic!(
                    "fixture {}/interactions.json tool {index} is missing result",
                    case.id()
                )
            });
            let result = OpenValue::try_from(result.clone()).unwrap_or_else(|error| {
                panic!(
                    "fixture {}/interactions.json tool {index} result is not an OpenUI value: {error}",
                    case.id()
                )
            });
            InteractionStep::Tool {
                name: name.to_owned(),
                result,
            }
        } else {
            panic!(
                "fixture {}/interactions.json interaction {index} has no click, type, or tool",
                case.id()
            );
        };
        steps.push(step);
    }
    (steps, expected)
}

fn interaction_target_ids(steps: &[InteractionStep]) -> Vec<String> {
    let mut ids = Vec::new();
    for step in steps {
        let id = match step {
            InteractionStep::Click(id) => id,
            InteractionStep::Type { id, .. } => id,
            InteractionStep::Tool { .. } => continue,
        };
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    ids
}

fn collect_marker_paths(
    node: &Node,
    markers: &BTreeMap<String, String>,
    found: &mut BTreeMap<String, crabui::InstancePath>,
) {
    match node {
        Node::Component(component) => {
            if component.component() == "Text" {
                if let Some(Node::Value(OpenValue::String(text))) = component.prop("text") {
                    if let Some(id) = markers.get(text) {
                        found.insert(id.clone(), component.path().clone());
                    }
                }
            }
            for prop in component.props() {
                collect_marker_paths(prop.value(), markers, found);
            }
        }
        Node::Array(items) => {
            for item in items {
                collect_marker_paths(item, markers, found);
            }
        }
        Node::Object(entries) => {
            for (_, value) in entries {
                collect_marker_paths(value, markers, found);
            }
        }
        Node::Action(action) => {
            for call in action.calls() {
                for argument in call.args() {
                    collect_marker_paths(argument, markers, found);
                }
            }
        }
        _ => {}
    }
}

fn interaction_target_paths(
    case: &FixtureCase,
    source: &str,
    ids: &[String],
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
) -> BTreeMap<String, crabui::InstancePath> {
    if ids.is_empty() {
        return BTreeMap::new();
    }
    let parsed = parse_with_functions(source, library, functions);
    let mut replacements = Vec::new();
    let mut markers = BTreeMap::new();
    for (index, id) in ids.iter().enumerate() {
        let statement = parsed
            .statements()
            .iter()
            .find(|statement| {
                statement.name() == id && statement.kind() == crabui::StatementKind::Value
            })
            .unwrap_or_else(|| {
                panic!(
                    "fixture {} interaction target {id:?} is not a value statement",
                    case.id()
                )
            });
        let span = statement.span();
        let marker = format!("__crabui_interaction_target_{index}__");
        markers.insert(marker.clone(), id.clone());
        let original = &source[span.start()..span.end()];
        let trailing = if original.ends_with("\r\n") {
            "\r\n"
        } else if original.ends_with('\n') {
            "\n"
        } else {
            ""
        };
        replacements.push((
            span.start(),
            span.end(),
            format!("{id} = Text(\"{marker}\"){trailing}"),
        ));
    }
    replacements.sort_by_key(|(start, _, _)| std::cmp::Reverse(*start));
    let mut marked = source.to_owned();
    for (start, end, replacement) in replacements {
        marked.replace_range(start..end, &replacement);
    }
    let marked_snapshot = parse_with_functions(&marked, library, functions);
    let mut found = BTreeMap::new();
    if let Some(root) = marked_snapshot.evaluated_tree().root() {
        collect_marker_paths(root, &markers, &mut found);
    }
    for id in ids {
        assert!(
            found.contains_key(id),
            "fixture {} interaction target {id:?} did not resolve to an instance path",
            case.id()
        );
    }
    found
}

fn project_host_event(event: &HostEvent) -> Value {
    let mut object = Map::new();
    match event.kind() {
        HostEventKind::ContinueConversation { message, context } => {
            object.insert(
                "type".to_owned(),
                Value::String("continue_conversation".to_owned()),
            );
            object.insert(
                "humanFriendlyMessage".to_owned(),
                Value::String(message.clone()),
            );
            if let Some(context) = context {
                let mut params = Map::new();
                params.insert("context".to_owned(), context.to_json());
                object.insert("params".to_owned(), Value::Object(params));
            }
        }
        HostEventKind::OpenUrl { url } => {
            object.insert("type".to_owned(), Value::String("open_url".to_owned()));
            object.insert(
                "humanFriendlyMessage".to_owned(),
                Value::String(String::new()),
            );
            object.insert("params".to_owned(), json!({ "url": url }));
        }
        HostEventKind::CustomAction { name, params } => {
            object.insert("type".to_owned(), Value::String(name.clone()));
            object.insert(
                "humanFriendlyMessage".to_owned(),
                Value::String(String::new()),
            );
            object.insert("params".to_owned(), Value::Object(params.to_json()));
        }
    }
    match event.form_name() {
        Some(name) => {
            object.insert("formName".to_owned(), Value::String(name.to_owned()));
            let mut wrapped = Map::new();
            wrapped.insert(name.to_owned(), Value::Object(event.form_state().to_json()));
            object.insert("formState".to_owned(), Value::Object(wrapped));
        }
        None => {
            object.insert(
                "formState".to_owned(),
                Value::Object(event.form_state().to_json()),
            );
        }
    }
    Value::Object(object)
}

fn compare_interaction_events(
    expected: &Value,
    actual: &[HostEvent],
    mismatches: &mut Vec<String>,
) {
    let Some(expected_entries) = expected.as_array() else {
        mismatches.push(format!("expected events must be an array, got {expected}"));
        return;
    };
    if expected_entries.len() != actual.len() {
        mismatches.push(format!(
            "events: expected {} entries, got {}",
            expected_entries.len(),
            actual.len()
        ));
    }
    for (index, (want, got)) in expected_entries.iter().zip(actual.iter()).enumerate() {
        let Some(want_object) = want.as_object() else {
            mismatches.push(format!("events[{index}]: expected entry must be an object"));
            continue;
        };
        let got_json = project_host_event(got);
        for (key, want_value) in want_object {
            if key == "formName" && want_value.is_null() {
                let absent_or_null = match got_json.get("formName") {
                    None | Some(Value::Null) => true,
                    Some(_) => false,
                };
                if !absent_or_null {
                    mismatches.push(format!(
                        "events[{index}].formName: expected null (absent or null), got {}",
                        got_json.get("formName").cloned().unwrap_or(Value::Null)
                    ));
                }
                continue;
            }
            match got_json.get(key) {
                Some(got_value) if got_value == want_value => {}
                Some(got_value) => mismatches.push(format!(
                    "events[{index}].{key}: expected {want_value}, got {got_value}"
                )),
                None => mismatches.push(format!(
                    "events[{index}].{key}: expected {want_value}, got <missing>"
                )),
            }
        }
    }
}

fn compare_interaction_state(
    expected: &Value,
    snapshot_state: &crabui::Object,
    mismatches: &mut Vec<String>,
) {
    let Some(want_object) = expected.as_object() else {
        mismatches.push(format!("expected state must be an object, got {expected}"));
        return;
    };
    for (key, want_value) in want_object {
        let got = snapshot_state.get(key).map(OpenValue::to_json);
        match got {
            Some(got_value) if &got_value == want_value => {}
            Some(got_value) => mismatches.push(format!(
                "state.{key}: expected {want_value}, got {got_value}"
            )),
            None => mismatches.push(format!("state.{key}: expected {want_value}, got <missing>")),
        }
    }
}

fn compare_interaction_tool_calls(
    expected: &Value,
    actual: &[RecordedToolCall],
    mismatches: &mut Vec<String>,
) {
    let Some(want_entries) = expected.as_array() else {
        mismatches.push(format!(
            "expected toolCalls must be an array, got {expected}"
        ));
        return;
    };
    if want_entries.len() != actual.len() {
        mismatches.push(format!(
            "toolCalls: expected {} entries, got {}",
            want_entries.len(),
            actual.len()
        ));
    }
    for (index, (want, got)) in want_entries.iter().zip(actual.iter()).enumerate() {
        let got_json = json!({
            "tool": got.tool,
            "args": Value::Object(got.args.to_json()),
        });
        if want != &got_json {
            mismatches.push(format!(
                "toolCalls[{index}]: expected {want}, got {got_json}"
            ));
        }
    }
}

fn record_tool_call(tool_calls: &mut Vec<RecordedToolCall>, call: RecordedToolCall) {
    if tool_calls.last() != Some(&call) {
        tool_calls.push(call);
    }
}

fn resolve_host_effects(
    session: &mut Session,
    effects: impl IntoIterator<Item = HostEffect>,
    events: &mut Vec<HostEvent>,
    scripted: &BTreeMap<String, OpenValue>,
    tool_calls: &mut Vec<RecordedToolCall>,
    mismatches: &mut Vec<String>,
) {
    let mut queue: VecDeque<HostEffect> = effects.into_iter().collect();
    let mut guard = 0usize;
    while let Some(effect) = queue.pop_front() {
        let HostEffect::ToolCall(request) = effect else {
            continue;
        };
        let call = RecordedToolCall {
            tool: request.tool().to_owned(),
            args: request.arguments().clone(),
        };
        record_tool_call(tool_calls, call);
        let Some(result) = scripted.get(request.tool()) else {
            mismatches.push(format!(
                "tool call {:?} has no scripted tool interaction result",
                request.tool()
            ));
            break;
        };
        let resolved = session.dispatch(Command::ResolveTool {
            request_id: request.request_id(),
            outcome: ToolOutcome::Success(result.clone()),
        });
        if resolved.mode != RuntimeMode::Ready {
            mismatches.push(format!(
                "resolving tool call {:?} left Ready mode: {:?}",
                request.tool(),
                resolved.mode
            ));
        }
        events.extend(resolved.events);
        queue.extend(resolved.effects);
        guard += 1;
        if guard > 1_024 {
            mismatches.push("scripted host loop did not settle".to_owned());
            break;
        }
    }
}

#[allow(clippy::too_many_lines)]
fn run_interaction_fixture(
    case: &FixtureCase,
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
) -> Option<ConformanceOutcome> {
    let fixture = case.interactions()?;
    let (steps, expected) = parse_interaction_fixture(case, &fixture);
    let expected_object = expected
        .as_object()
        .unwrap_or_else(|| panic!("fixture {} expected must be an object", case.id()));
    let expected_events = expected_object
        .get("events")
        .unwrap_or_else(|| panic!("fixture {} expected is missing events", case.id()));
    let expected_state = expected_object.get("state");
    let expected_tool_calls = expected_object.get("toolCalls");

    let input = case.input().unwrap_or_else(|| {
        panic!(
            "interaction fixture {} is missing input.oui or chunks.json",
            case.id()
        )
    });
    let FixtureInput::Input(source) = input else {
        panic!("interaction fixture {} must use input.oui", case.id());
    };

    let target_ids = interaction_target_ids(&steps);
    let targets = interaction_target_paths(case, &source, &target_ids, library, functions);

    let mut catalog = ToolCatalog::new();
    for step in &steps {
        if let InteractionStep::Tool { name, .. } = step {
            catalog.insert(name.clone());
        }
    }
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = catalog;
    config.custom_functions = functions.clone();
    let runtime = Runtime::new(library.clone(), config).expect("valid interaction runtime");

    let mut scripted = BTreeMap::new();
    let mut step_index = 0usize;
    while let Some(InteractionStep::Tool { name, result }) = steps.get(step_index) {
        scripted.insert(name.clone(), result.clone());
        step_index += 1;
    }

    let mut mismatches = Vec::new();
    let mut events = Vec::new();
    let mut tool_calls = Vec::new();
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    events.extend(open.events);
    resolve_host_effects(
        &mut session,
        open.effects,
        &mut events,
        &scripted,
        &mut tool_calls,
        &mut mismatches,
    );

    for (offset, step) in steps[step_index..].iter().enumerate() {
        let step_number = step_index + offset;
        match step {
            InteractionStep::Tool { name, result } => {
                scripted.insert(name.clone(), result.clone());
            }
            InteractionStep::Click(id) => {
                let path = targets
                    .get(id)
                    .unwrap_or_else(|| panic!("fixture {} missing target {id:?}", case.id()));
                let outcome = session.dispatch(Command::TriggerAction {
                    component: path.clone(),
                });
                events.extend(outcome.events);
                resolve_host_effects(
                    &mut session,
                    outcome.effects,
                    &mut events,
                    &scripted,
                    &mut tool_calls,
                    &mut mismatches,
                );
            }
            InteractionStep::Type { id, text } => {
                let path = targets
                    .get(id)
                    .unwrap_or_else(|| panic!("fixture {} missing target {id:?}", case.id()));
                let outcome = session.dispatch(Command::FieldChange {
                    target: path.clone(),
                    value: OpenValue::String(text.clone()),
                });
                events.extend(outcome.events);
                resolve_host_effects(
                    &mut session,
                    outcome.effects,
                    &mut events,
                    &scripted,
                    &mut tool_calls,
                    &mut mismatches,
                );
            }
        }
        if session.snapshot().mode() != RuntimeMode::Ready {
            mismatches.push(format!(
                "interaction step {step_number} left Ready mode: {:?}",
                session.snapshot().mode()
            ));
        }
    }

    compare_interaction_events(expected_events, &events, &mut mismatches);
    if let Some(state) = expected_state {
        compare_interaction_state(state, session.snapshot().state(), &mut mismatches);
    }
    if let Some(tool_calls_expected) = expected_tool_calls {
        compare_interaction_tool_calls(tool_calls_expected, &tool_calls, &mut mismatches);
    }

    Some(if mismatches.is_empty() {
        ConformanceOutcome::Pass
    } else {
        ConformanceOutcome::Fail(mismatches)
    })
}

fn run_fixture(
    case: &FixtureCase,
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
) -> ConformanceOutcome {
    if let Some(outcome) = run_validation_fixture(case) {
        return outcome;
    }
    let expected = case
        .expected()
        .unwrap_or_else(|| panic!("program fixture {} is missing expected.json", case.id()));
    let input = case.input().unwrap_or_else(|| {
        panic!(
            "program fixture {} is missing input.oui or chunks.json",
            case.id()
        )
    });
    let mut mismatches = Vec::new();
    if let Some(patch) = case.patch() {
        let FixtureInput::Input(current) = input else {
            panic!("editing fixture {} must use input.oui", case.id());
        };
        let merged = merge_statements(&current, &patch, library);
        let merged_source = merged.merged_source();
        let batch = parse_with(merged_source, library, &Limits::default());
        if merged.diagnostics() != batch.diagnostics() {
            mismatches.push(format!(
                "merge diagnostics differ from batch parse for {}",
                case.id()
            ));
        }
        let merged_metadata: Vec<&str> = merged
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect();
        let batch_metadata: Vec<&str> = batch
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect();
        if merged_metadata != batch_metadata {
            mismatches.push(format!(
                "merge statements differ from batch parse for {}",
                case.id()
            ));
        }
        let snapshot = parse_with_functions(merged_source, library, functions);
        let mut actual = program_summary(&snapshot);
        actual["statements"] = json!(merged_statement_names(merged_source));
        mismatches.extend(compare_expected_result(&expected, &actual));

        // Keep the public batch-parse view and merge metadata in agreement.
        if parse(merged_source, library) != batch {
            mismatches.push(format!(
                "batch parse is not deterministic for {}",
                case.id()
            ));
        }
    } else {
        match input {
            FixtureInput::Input(source) => {
                let snapshot = parse_with_functions(&source, library, functions);
                let actual = program_summary(&snapshot);
                mismatches.extend(compare_expected_result(&expected, &actual));
                if case.id().contains("roundtrip") {
                    mismatches.extend(roundtrip_mismatches(
                        case, &snapshot, library, functions, "input",
                    ));
                }
            }
            FixtureInput::Chunks(chunks) => {
                mismatches.extend(streaming_mismatches(
                    case, &chunks, &expected, library, functions,
                ));
            }
        }
    }
    if let Some(interaction_outcome) = run_interaction_fixture(case, library, functions) {
        if let ConformanceOutcome::Fail(interaction_mismatches) = interaction_outcome {
            mismatches.extend(
                interaction_mismatches
                    .into_iter()
                    .map(|mismatch| format!("interaction: {mismatch}")),
            );
        }
    }
    if mismatches.is_empty() {
        ConformanceOutcome::Pass
    } else {
        ConformanceOutcome::Fail(mismatches)
    }
}

fn root_summary(snapshot: &ProgramSnapshot) -> Value {
    snapshot
        .evaluated_tree()
        .root()
        .map(node_to_json)
        .unwrap_or(Value::Null)
}

fn roundtrip_mismatches(
    case: &FixtureCase,
    snapshot: &ProgramSnapshot,
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
    label: &str,
) -> Vec<String> {
    let serialized = serialize(snapshot, library);
    let reparsed = parse_with_functions(&serialized, library, functions);
    let expected_root = root_summary(snapshot);
    let actual_root = root_summary(&reparsed);
    if expected_root == actual_root {
        Vec::new()
    } else {
        vec![format!(
            "{label} round-trip root mismatch for {}: serialized {serialized:?}, expected {expected_root}, got {actual_root}",
            case.id()
        )]
    }
}

fn run_area(
    area: &str,
    manifest: &XfailManifest,
    mut runner: impl FnMut(&FixtureCase) -> ConformanceOutcome,
) -> Vec<String> {
    let cases = common::discover_area_fixtures(area);
    let area_ids: Vec<String> = cases.iter().map(|case| case.id().to_owned()).collect();
    let mut outcomes = BTreeMap::new();
    for case in &cases {
        outcomes.insert(case.id().to_owned(), runner(case));
    }
    strict_xfail_accounting(&area_ids, &outcomes, &manifest.for_area(area))
}

fn run_area_conformance(area: &str) {
    let manifest = load_xfail_manifest();
    let library = load_validated_library();
    let functions = fixture_functions();
    let failures = run_area(area, &manifest, |case| {
        run_fixture(case, &library, &functions)
    });
    if !failures.is_empty() {
        panic!("{area} conformance area failed:\n{}", failures.join("\n"));
    }
}

#[test]
fn actions_area_conformance() {
    run_area_conformance("actions");
}

#[test]
fn interaction_conformance_replays_every_vendored_interaction_fixture() {
    let manifest = load_xfail_manifest();
    assert!(
        manifest.is_empty(),
        "interaction conformance requires an empty strict xfail manifest: {:?}",
        manifest.ids().collect::<Vec<_>>()
    );
    let library = load_validated_library();
    let functions = fixture_functions();
    let interaction_cases: Vec<FixtureCase> = discover_fixtures()
        .into_iter()
        .filter(|case| case.interactions().is_some())
        .collect();
    assert_eq!(
        interaction_cases.len(),
        12,
        "vendored OpenUI 1.0 snapshot must contain twelve interaction fixtures: {:?}",
        interaction_cases
            .iter()
            .map(FixtureCase::id)
            .collect::<Vec<_>>()
    );
    for case in interaction_cases {
        let outcome = run_interaction_fixture(&case, &library, &functions)
            .unwrap_or_else(|| panic!("fixture {} has interactions.json", case.id()));
        assert_eq!(
            outcome,
            ConformanceOutcome::Pass,
            "interaction fixture {} failed",
            case.id()
        );
    }
}

#[test]
fn interaction_comparison_uses_listed_event_keys_null_form_name_state_keys_and_call_order() {
    let library = load_validated_library();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    let runtime = Runtime::new(library, config).expect("valid runtime");
    let source = "$extra = \"kept\"\nroot = Stack([field, send])\nfield = Input(\"note\", \"Note\")\nsend = Button(\"Send\", @ToAssistant(\"hi\"))\n";
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    let changed = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("field path"),
        value: OpenValue::String("rush".to_owned()),
    });
    assert!(changed.diagnostics.is_empty(), "{:?}", changed.diagnostics);
    let sent = session.dispatch(Command::TriggerAction {
        component: "root.children[1]".parse().expect("button path"),
    });
    assert_eq!(sent.events.len(), 1);

    let mut mismatches = Vec::new();
    compare_interaction_events(
        &json!([{
            "type": "continue_conversation",
            "humanFriendlyMessage": "hi",
            "formName": null
        }]),
        &sent.events,
        &mut mismatches,
    );
    assert!(mismatches.is_empty(), "{mismatches:?}");
    compare_interaction_events(
        &json!([{"type": "continue_conversation", "formName": "unexpected"}]),
        &sent.events,
        &mut mismatches,
    );
    assert!(
        mismatches.iter().any(|line| line.contains("formName")),
        "{mismatches:?}"
    );

    mismatches.clear();
    compare_interaction_state(
        &json!({"$extra": "kept"}),
        session.snapshot().state(),
        &mut mismatches,
    );
    assert!(mismatches.is_empty(), "{mismatches:?}");
    compare_interaction_state(
        &json!({"$missing": 1}),
        session.snapshot().state(),
        &mut mismatches,
    );
    assert!(
        mismatches.iter().any(|line| line.contains("$missing")),
        "{mismatches:?}"
    );

    let call_a = RecordedToolCall {
        tool: "a".to_owned(),
        args: crabui::Object::new(),
    };
    let call_b = RecordedToolCall {
        tool: "b".to_owned(),
        args: crabui::Object::new(),
    };
    let mut calls = Vec::new();
    record_tool_call(&mut calls, call_a.clone());
    record_tool_call(&mut calls, call_a.clone());
    record_tool_call(&mut calls, call_b.clone());
    record_tool_call(&mut calls, call_a);
    assert_eq!(calls.len(), 3, "consecutive identical calls collapse once");

    mismatches.clear();
    compare_interaction_tool_calls(
        &json!([
            {"tool": "a", "args": {}},
            {"tool": "b", "args": {}},
            {"tool": "a", "args": {}}
        ]),
        &calls,
        &mut mismatches,
    );
    assert!(mismatches.is_empty(), "{mismatches:?}");
    compare_interaction_tool_calls(
        &json!([
            {"tool": "b", "args": {}},
            {"tool": "a", "args": {}},
            {"tool": "a", "args": {}}
        ]),
        &calls,
        &mut mismatches,
    );
    assert!(!mismatches.is_empty(), "tool call order is compared");
}

#[test]
fn editing_area_conformance() {
    run_area_conformance("editing");
}

#[test]
fn entry_area_conformance() {
    run_area_conformance("entry");
}

#[test]
fn errors_area_conformance() {
    run_area_conformance("errors");
}

#[test]
fn evaluation_area_conformance() {
    run_area_conformance("evaluation");
}

#[test]
fn grammar_area_conformance() {
    run_area_conformance("grammar");
}

#[test]
fn state_area_conformance() {
    run_area_conformance("state");
}

#[test]
fn streaming_area_conformance() {
    run_area_conformance("streaming");
}

#[test]
fn program_adapter_reports_deterministic_results_for_every_fixture() {
    let library = load_validated_library();
    let functions = fixture_functions();
    for case in discover_fixtures() {
        let first = run_fixture(&case, &library, &functions);
        let second = run_fixture(&case, &library, &functions);
        assert_eq!(
            first,
            second,
            "runner must be deterministic for {}",
            case.id()
        );
        if let ConformanceOutcome::Fail(mismatches) = first {
            assert!(
                !mismatches.is_empty(),
                "failing fixture {} must report at least one mismatch",
                case.id()
            );
        }
    }
}

#[test]
fn streaming_preview_check_catches_mismatched_final_preview() {
    let library = load_validated_library();
    let functions = fixture_functions();
    let case = discover_fixtures()
        .into_iter()
        .find(|case| case.id() == "streaming/006-truncated-string-escape")
        .expect("streaming/006 fixture");
    let chunks = case.chunks().expect("streaming fixture chunks");
    let expected = case.expected().expect("streaming fixture expected");

    assert!(
        streaming_mismatches(&case, &chunks, &expected, &library, &functions).is_empty(),
        "matching fixture must pass streaming preview checks"
    );

    let mut wrong_incomplete = expected.clone();
    wrong_incomplete["incomplete"] = json!(
        !expected["incomplete"]
            .as_bool()
            .expect("boolean incomplete")
    );
    let mismatches = streaming_mismatches(&case, &chunks, &wrong_incomplete, &library, &functions);
    assert!(
        mismatches.iter().any(|line| {
            line.starts_with("streamed final preview:") && line.contains("incomplete")
        }),
        "mismatched incomplete preview must fail: {mismatches:#?}"
    );

    let mut wrong_root = expected.clone();
    wrong_root["root"]["props"]["children"][0]["props"]["text"] = json!("broken");
    let mismatches = streaming_mismatches(&case, &chunks, &wrong_root, &library, &functions);
    assert!(
        mismatches
            .iter()
            .any(|line| line.starts_with("streamed final preview: root:")),
        "mismatched root preview must fail: {mismatches:#?}"
    );
}

#[test]
fn area_runner_reports_every_mismatch_in_one_combined_failure() {
    let failures = run_area("actions", &XfailManifest::default(), |case| {
        ConformanceOutcome::Fail(vec![
            format!("first mismatch for {}", case.id()),
            format!("second mismatch for {}", case.id()),
        ])
    });
    let expected_ids = discover_area_fixture_ids("actions");
    assert_eq!(expected_ids.len(), 10);
    for id in expected_ids {
        for label in ["first mismatch", "second mismatch"] {
            let needle = format!("{label} for {id}");
            assert!(
                failures.iter().any(|line| line.contains(&needle)),
                "missing {needle:?} in combined failure: {failures:#?}"
            );
        }
    }
}

#[test]
fn area_runner_rejects_stale_manifest_id_in_its_area() {
    let manifest =
        XfailManifest::parse(r#"{"actions/999-stale":{"reason":"stale","milestone":"P1"}}"#)
            .expect("stale manifest");
    let failures = run_area("actions", &manifest, |_| ConformanceOutcome::Pass);
    assert!(
        failures
            .iter()
            .any(|line| line.contains("stale xfail manifest id actions/999-stale")),
        "area accounting must flag stale ids in the area: {failures:#?}"
    );
}
