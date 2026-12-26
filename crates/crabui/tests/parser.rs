//! Public-API tests for `crabui::parser` source preparation and summaries.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::diagnostics::{DiagnosticSource, codes};
use crabui::parser::{StatementKind, parse};

#[test]
fn empty_and_whitespace_only_input_is_an_empty_program_without_errors() {
    let library = load_validated_library();

    for source in ["", "   \n\t  \r\n", "// only a comment\n# and another\n"] {
        let snapshot = parse(source, &library);
        assert!(snapshot.is_empty(), "source {source:?} should be empty");
        assert!(snapshot.statements().is_empty(), "source {source:?}");
        assert!(
            snapshot.diagnostics().is_empty(),
            "source {source:?}: {:?}",
            snapshot.diagnostics()
        );
    }
}

#[test]
fn parse_failed_fires_only_for_non_empty_prepared_text_with_no_valid_statements() {
    let library = load_validated_library();

    let snapshot = parse("just prose\nstill prose\n", &library);
    assert!(snapshot.is_empty());
    assert_eq!(snapshot.diagnostics().len(), 1);
    let diagnostic = &snapshot.diagnostics()[0];
    assert_eq!(diagnostic.source(), DiagnosticSource::Parser);
    assert_eq!(diagnostic.code(), codes::PARSE_FAILED);

    let mixed = parse("root = Stack([])\nthis is not a statement\n", &library);
    assert_eq!(mixed.statements().len(), 1);
    assert!(
        mixed
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::PARSE_FAILED)
    );
}

#[test]
fn source_preparation_extracts_joined_fences_and_ignores_prose() {
    let library = load_validated_library();
    let source = "First part:\n```openui\nroot = Stack([a, b])\na = Text(\"use ``` here\")\n```\nAnd the rest, in a fence that is never closed:\n```openui\nb = Text(\"B\")\n";
    let snapshot = parse(source, &library);
    let names: Vec<&str> = snapshot
        .statements()
        .iter()
        .map(|statement| statement.name())
        .collect();
    assert_eq!(names, ["root", "a", "b"]);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| {
                let span = statement.span();
                &source[span.start()..span.end()]
            })
            .collect::<Vec<_>>(),
        [
            "root = Stack([a, b])",
            "a = Text(\"use ``` here\")",
            "b = Text(\"B\")",
        ]
    );
}

#[test]
fn source_preparation_strips_comments_only_outside_strings_and_trims() {
    let library = load_validated_library();
    let source = "  root = Stack([t, u, v]) // the page\n# a note line\nt = Text(\"a // not a comment\")\nu = Text('b # not a comment either')\nv = Text(\"line one\n// still inside the string\")  \n";
    let snapshot = parse(source, &library);
    let names: Vec<&str> = snapshot
        .statements()
        .iter()
        .map(|statement| statement.name())
        .collect();
    assert_eq!(names, ["root", "t", "u", "v"]);
    let root_span = snapshot.statements()[0].span();
    assert_eq!(
        &source[root_span.start()..root_span.end()],
        "root = Stack([t, u, v])"
    );
    let v_span = snapshot.statements()[3].span();
    assert_eq!(
        &source[v_span.start()..v_span.end()],
        "v = Text(\"line one\n// still inside the string\")"
    );
}

#[test]
fn statement_boundaries_handle_multiline_brackets_strings_and_ternaries() {
    let library = load_validated_library();

    let brackets = "root = Stack([\na,\nb\n])\na = Text(\"A\")\nb = Text(\"B\")\n";
    let snapshot = parse(brackets, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "a", "b"]
    );

    let ternary = "$dark = false\nroot = $dark\n  ? darkPage\n  : lightPage\ndarkPage = Card(\"Dark\")\nlightPage = Card(\"Light\")\n";
    let snapshot = parse(ternary, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["$dark", "root", "darkPage", "lightPage"]
    );
    assert_eq!(snapshot.statements()[0].kind(), StatementKind::State);
    let root_span = snapshot.statements()[1].span();
    assert_eq!(
        &ternary[root_span.start()..root_span.end()],
        "root = $dark\n  ? darkPage\n  : lightPage"
    );
}

#[test]
fn statement_kinds_follow_the_spec_classification_order() {
    let library = load_validated_library();
    let source = "$x = 1\nq = Query(\"tool\", {}, {})\nm = Mutation(\"tool\", {})\n$q = Query(\"tool\", {}, {})\n$m = Mutation(\"tool\", {})\nv = 2\n";
    let snapshot = parse(source, &library);
    let kinds: Vec<StatementKind> = snapshot
        .statements()
        .iter()
        .map(|statement| statement.kind())
        .collect();
    assert_eq!(
        kinds,
        [
            StatementKind::State,
            StatementKind::Query,
            StatementKind::Mutation,
            StatementKind::Query,
            StatementKind::Mutation,
            StatementKind::Value,
        ]
    );
}

#[test]
fn statement_spans_are_utf8_byte_ranges_into_the_original_source() {
    let library = load_validated_library();
    let source = "  // note\n  root = Stack([Text(\"héllo 😀\")])\n";
    let snapshot = parse(source, &library);
    assert_eq!(snapshot.statements().len(), 1);
    let span = snapshot.statements()[0].span();
    assert!(source.is_char_boundary(span.start()));
    assert!(source.is_char_boundary(span.end()));
    assert_eq!(
        &source[span.start()..span.end()],
        "root = Stack([Text(\"héllo 😀\")])"
    );
}
