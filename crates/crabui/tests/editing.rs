//! Public-API tests for incremental statement merging (`language.md` §7).

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::Limits;
use crabui::diagnostics::{DiagnosticSource, codes};
use crabui::parser::{MergeResult, merge_statements, parse};
use crabui::value::Value;

fn statement_names(source: &str, library: &crabui::ValidatedLibrary) -> Vec<String> {
    parse(source, library)
        .statements()
        .iter()
        .map(|statement| statement.name().to_owned())
        .collect()
}

#[test]
fn merge_replaces_existing_statements_in_place_and_appends_new_names() {
    let library = load_validated_library();
    let current = "root = Stack([a, b]) // page root\na = Text(\"A\")\nb = Text(\"B\")\n";
    let patch = "root = Stack([a, b, c])\na = Text(\"A2\")\nc = Text(\"C\")\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        result.merged_source(),
        "root = Stack([a, b, c]) // page root\na = Text(\"A2\")\nb = Text(\"B\")\nc = Text(\"C\")\n"
    );
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "a", "b", "c"]
    );
    assert_eq!(
        result
            .statements()
            .iter()
            .map(|statement| statement.name().to_owned())
            .collect::<Vec<_>>(),
        ["root", "a", "b", "c"]
    );
    assert_eq!(
        result.diagnostics(),
        parse(result.merged_source(), &library).diagnostics()
    );
}

#[test]
fn merge_keeps_unmatched_names_and_preserves_multiline_formatting() {
    let library = load_validated_library();
    let current = "root = Stack([a, title])\n  a = Text(\"A\")\ntitle = $open\n  ? \"Open\"\n  : \"Closed\"\n";
    let patch = "$open = true\n";

    let result = merge_statements(current, patch, &library);
    assert!(
        result.merged_source().contains("  a = Text(\"A\")\n"),
        "untouched indentation must be preserved: {:?}",
        result.merged_source()
    );
    assert!(
        result
            .merged_source()
            .contains("title = $open\n  ? \"Open\"\n  : \"Closed\"\n"),
        "multiline statement text must be preserved: {:?}",
        result.merged_source()
    );
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "a", "title", "$open"]
    );
}

#[test]
fn merge_deletes_statements_on_top_level_literal_null_including_state() {
    let library = load_validated_library();
    let current = "root = Stack([a])\n$x = 1\na = Text(\"A\")\nignore = Text(\"Gone\")\n";
    let patch = "$x = null\nignore = null\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        result.merged_source(),
        "root = Stack([a])\na = Text(\"A\")\n"
    );
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "a"]
    );
    assert!(result.program().state_defaults().is_empty());
}

#[test]
fn merge_treats_computed_null_expressions_as_bindings_not_deletions() {
    let library = load_validated_library();
    let current = "root = Stack([x])\nx = Text(\"old\")\n";
    let patch = "x = null == null\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "x"]
    );
    let x = result
        .program()
        .statements()
        .iter()
        .find(|statement| statement.name() == "x")
        .expect("x statement");
    assert_eq!(x.kind(), crabui::StatementKind::Value);
}

#[test]
fn merge_extracts_fenced_patch_and_ignores_reply_prose() {
    let library = load_validated_library();
    let current = "root = Stack([a, b])\na = Text(\"A\")\nb = Text(\"B\")\n";
    let patch =
        "Sure! I changed a.\n```openui\na = Text(\"A2\")\n```\nLet me know if you want more.\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        result.merged_source(),
        "root = Stack([a, b])\na = Text(\"A2\")\nb = Text(\"B\")\n"
    );
    let root = match result.program().evaluated_tree().root() {
        Some(crabui::parser::Node::Component(root)) => root,
        other => panic!("expected Stack root, got {other:?}"),
    };
    let children = match root.prop("children") {
        Some(crabui::parser::Node::Array(children)) => children,
        other => panic!("expected children array, got {other:?}"),
    };
    let first_text = match &children[0] {
        crabui::parser::Node::Component(component) => component.prop("text"),
        other => panic!("expected Text component, got {other:?}"),
    };
    assert_eq!(
        first_text,
        Some(&crabui::parser::Node::Value(Value::String("A2".into())))
    );
}

#[test]
fn merge_deleting_absent_name_is_a_no_op_and_keeps_current_formatting() {
    let library = load_validated_library();
    let current = "root = Stack([])   // keep spacing\n";
    let patch = "missing = null\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(result.merged_source(), current);
    assert_eq!(statement_names(result.merged_source(), &library), ["root"]);
}

#[test]
fn merge_garbage_collects_unreachable_values_but_keeps_state_and_tool_argument_refs() {
    let library = load_validated_library();
    let current = "root = Stack([a])\n$x = 1\na = Text(\"A\")\nb = Text(\"B\")\nq = Query(\"fetch\", args, {})\nargs = {n: 1}\nm = Mutation(\"save\", {payload: data})\ndata = Text(\"payload\")\ndead = Text(\"D\")\n";
    let patch = "a = Text(\"A2\")\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "$x", "a", "q", "args", "m", "data"]
    );
    let kinds: Vec<crabui::StatementKind> = result
        .statements()
        .iter()
        .map(|statement| statement.kind())
        .collect();
    assert_eq!(
        kinds,
        [
            crabui::StatementKind::Value,
            crabui::StatementKind::State,
            crabui::StatementKind::Value,
            crabui::StatementKind::Query,
            crabui::StatementKind::Value,
            crabui::StatementKind::Mutation,
            crabui::StatementKind::Value,
        ]
    );
    assert!(
        result.merged_source().contains("$x = 1\n"),
        "state declaration must be kept: {:?}",
        result.merged_source()
    );
}

#[test]
fn merge_keeps_transitive_dependencies_of_state_defaults_during_garbage_collection() {
    let library = load_validated_library();
    let current = "root = Stack([])\n$count = initial\ninitial = fallback\nfallback = 42\n";
    let patch = "root = Stack([])\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "$count", "initial", "fallback"]
    );
    assert_eq!(
        result.program().state_defaults().get("$count"),
        Some(&Value::from_f64(42.0))
    );
    assert_eq!(result.program().orphans(), Vec::<String>::new());
}

#[test]
fn merge_without_root_keeps_non_reachable_statements_and_preserves_fallback_analysis() {
    let library = load_validated_library();
    let current = "page = Stack([a])\na = Text(\"A\")\nx = Text(\"X\")\n";
    let patch = "x = Text(\"X2\")\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["page", "a", "x"]
    );
    assert_eq!(result.program().entry(), Some("page"));
    assert_eq!(result.program().orphans(), ["x"]);
    let no_root = result
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == crabui::diagnostics::codes::NO_ROOT)
        .expect("no-root diagnostic");
    assert_eq!(
        no_root.severity(),
        Some(crabui::diagnostics::DiagnosticSeverity::Warning)
    );
    let children = match result.program().evaluated_tree().root() {
        Some(crabui::parser::Node::Component(root)) => match root.prop("children") {
            Some(crabui::parser::Node::Array(children)) => children.clone(),
            other => panic!("expected children array, got {other:?}"),
        },
        other => panic!("expected fallback Stack root, got {other:?}"),
    };
    assert_eq!(children.len(), 1);
    let text = match &children[0] {
        crabui::parser::Node::Component(component) => component.prop("text"),
        other => panic!("expected Text component, got {other:?}"),
    };
    assert_eq!(
        text,
        Some(&crabui::parser::Node::Value(Value::String("A".into())))
    );
}

#[test]
fn merge_adding_root_garbage_collects_previously_unreachable_values() {
    let library = load_validated_library();
    let current = "a = Text(\"A\")\nb = Text(\"B\")\n$x = 2\n";
    let patch = "root = Stack([a])\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["a", "$x", "root"]
    );
}

#[test]
fn merge_deleting_root_disables_garbage_collection() {
    let library = load_validated_library();
    let current = "$s = 1\nroot = Stack([a])\na = Text(\"A\")\nb = Text(\"B\")\n";
    let patch = "root = null\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["$s", "a", "b"]
    );
}

#[test]
fn merge_preserves_fenced_current_program_and_inserts_inside_the_fence() {
    let library = load_validated_library();
    let current = "Intro\n```openui\nroot = Stack([a])\na = Text(\"A\")\n```\nOutro\n";
    let patch = "root = Stack([a, b])\na = Text(\"A2\")\nb = Text(\"B\")\n";

    let result = merge_statements(current, patch, &library);
    assert_eq!(
        result.merged_source(),
        "Intro\n```openui\nroot = Stack([a, b])\na = Text(\"A2\")\nb = Text(\"B\")\n```\nOutro\n"
    );
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "a", "b"]
    );
}

#[test]
fn merge_reads_multiline_ternaries_in_both_current_and_patch() {
    let library = load_validated_library();
    let current = "root = Stack([t])\n$open = false\nt = Text(\"Closed\")\n";
    let patch = "$open = true\nt = $open\n  ? Text(\"Open\")\n  : Text(\"Closed\")\n";

    let result = merge_statements(current, patch, &library);
    assert!(
        result
            .merged_source()
            .contains("t = $open\n  ? Text(\"Open\")\n  : Text(\"Closed\")\n"),
        "multiline ternary patch statement must be kept intact: {:?}",
        result.merged_source()
    );
    assert_eq!(
        statement_names(result.merged_source(), &library),
        ["root", "$open", "t"]
    );
}

#[test]
fn merge_dedupes_current_and_patch_duplicates_with_last_definition_winning() {
    let library = load_validated_library();

    let current = "root = Stack([a])\na = Text(\"first\")\na = Text(\"second\")\n";
    let deduped = merge_statements(current, "", &library);
    assert_eq!(
        statement_names(deduped.merged_source(), &library),
        ["root", "a"]
    );
    assert_eq!(root_text(deduped.program()), "second");

    let patched = merge_statements(
        "root = Stack([x])\nx = Text(\"old\")\n",
        "x = Text(\"one\")\nx = Text(\"two\")\n",
        &library,
    );
    assert_eq!(
        statement_names(patched.merged_source(), &library),
        ["root", "x"]
    );
    assert_eq!(root_text(patched.program()), "two");
}

#[test]
fn merge_edits_winning_content_section_when_context_repeats_it_verbatim() {
    let library = load_validated_library();
    let program = "root = Stack([a])\na = Text(\"A\")";
    let current = format!("]]>openui:content\n{program}\n]]>openui:context\n{program}\n");

    let replaced = merge_statements(&current, "a = Text(\"B\")\n", &library);
    assert_eq!(
        replaced.merged_source(),
        "]]>openui:content\nroot = Stack([a])\na = Text(\"B\")\n]]>openui:context\nroot = Stack([a])\na = Text(\"A\")\n"
    );
    assert_eq!(
        statement_names(replaced.merged_source(), &library),
        ["root", "a"]
    );
    assert_eq!(root_text(replaced.program()), "B");

    let deleted = merge_statements(&current, "a = null\n", &library);
    assert_eq!(
        deleted.merged_source(),
        "]]>openui:content\nroot = Stack([a])\n]]>openui:context\nroot = Stack([a])\na = Text(\"A\")\n"
    );
    assert_eq!(statement_names(deleted.merged_source(), &library), ["root"]);
}

fn root_text(program: &crabui::ProgramSnapshot) -> String {
    let root = match program.evaluated_tree().root() {
        Some(crabui::parser::Node::Component(root)) => root,
        other => panic!("expected component root, got {other:?}"),
    };
    let children = match root.prop("children") {
        Some(crabui::parser::Node::Array(children)) => children,
        other => panic!("expected children array, got {other:?}"),
    };
    let first = match &children[0] {
        crabui::parser::Node::Component(component) => component,
        other => panic!("expected Text child, got {other:?}"),
    };
    match first.prop("text") {
        Some(crabui::parser::Node::Value(Value::String(text))) => text.clone(),
        other => panic!("expected string text, got {other:?}"),
    }
}

fn assert_fatal_limit(result: &MergeResult, expected_message: &str) {
    assert!(result.is_fatal());
    assert_eq!(result.merged_source(), "");
    assert!(result.statements().is_empty());
    assert!(result.program().statements().is_empty());
    assert_eq!(result.program().entry(), None);
    assert!(result.program().unresolved().is_empty());
    assert!(result.program().orphans().is_empty());
    assert!(result.program().evaluated_tree().root().is_none());
    assert_eq!(result.diagnostics().len(), 1);
    let diagnostic = &result.diagnostics()[0];
    assert_eq!(diagnostic.source(), DiagnosticSource::Parser);
    assert_eq!(diagnostic.code(), codes::LIMIT_EXCEEDED);
    assert_eq!(diagnostic.severity(), None);
    assert_eq!(diagnostic.message(), expected_message);
}

#[test]
fn merge_deleting_all_statements_is_not_fatal_and_yields_empty_source() {
    let library = load_validated_library();
    let current = "$v = \"kept\"\nroot = Stack([Text(\"a\")])\n";

    let result = merge_statements(current, "$v = null\nroot = null\n", &library);
    assert_eq!(result.merged_source(), "");
    assert!(!result.is_fatal());
    assert!(
        result
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::LIMIT_EXCEEDED
                && diagnostic.code() != codes::PARSE_EXCEPTION)
    );
    assert!(result.program().statements().is_empty());
    assert!(result.program().evaluated_tree().root().is_none());
}

#[test]
fn merge_rejects_raw_patch_over_source_byte_limit_before_preparation() {
    let library = load_validated_library();
    let current = "root = Stack([])\n";
    let patch = "x = 1\n".repeat(100_000);
    let max = Limits::default().max_source_bytes();
    assert!(patch.len() > max);

    let result = merge_statements(current, &patch, &library);
    assert_fatal_limit(&result, &format!("source exceeds limit of {max} bytes"));
}

#[test]
fn merge_rejects_raw_current_over_source_byte_limit_before_preparation() {
    let library = load_validated_library();
    let current = "x = 1\n".repeat(100_000);
    let max = Limits::default().max_source_bytes();
    assert!(current.len() > max);

    let result = merge_statements(&current, "root = Stack([])\n", &library);
    assert_fatal_limit(&result, &format!("source exceeds limit of {max} bytes"));
}

#[test]
fn merge_rejects_raw_patch_over_statement_limit_before_dedup() {
    let library = load_validated_library();
    let current = "root = Stack([])\n";
    let patch = "x=1\n".repeat(5_000);
    let limits = Limits::default();
    let max_bytes = limits.max_source_bytes();
    let max_statements = limits.max_statements();
    assert!(patch.len() <= max_bytes);

    let result = merge_statements(current, &patch, &library);
    assert_fatal_limit(
        &result,
        &format!("statement count exceeds limit of {max_statements}"),
    );
}

#[test]
fn merge_rejects_raw_current_over_statement_limit() {
    let library = load_validated_library();
    let current = "x=1\n".repeat(5_000);
    let limits = Limits::default();
    let max_statements = limits.max_statements();
    assert!(current.len() <= limits.max_source_bytes());

    let result = merge_statements(&current, "root = Stack([])\n", &library);
    assert_fatal_limit(
        &result,
        &format!("statement count exceeds limit of {max_statements}"),
    );
}
