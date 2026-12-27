//! Strict OpenUI 1.0 conformance harness skeleton and expected-result checks.

#[allow(dead_code)]
mod common;

use std::collections::BTreeMap;

use common::{
    ConformanceOutcome, FIXTURE_CASE_COUNT, FixtureCase, FixtureInput, XfailIssue, XfailManifest,
    compare_expected_result, discover_area_fixture_ids, discover_fixture_ids, discover_fixtures,
    load_validated_library, load_xfail_manifest, strict_xfail_accounting,
};
use crabui::diagnostics::codes;
use crabui::parser::{
    ComponentInstance, CustomFunctionError, CustomFunctions, Node, ProgramSnapshot, StreamParser,
    merge_statements, parse, parse_with, parse_with_functions,
};
use crabui::serialize::serialize;
use crabui::validation::validate_value;
use crabui::value::Value as OpenValue;
use crabui::{DiagnosticSource, Limits, ValidatedLibrary};
use serde_json::{Value, json};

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
