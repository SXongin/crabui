//! Public-API tests for the stateful streaming parser and staged diagnostics.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::diagnostics::codes;
use crabui::parser::{StreamParser, parse, parse_with_functions};
use crabui::{CustomFunctionError, CustomFunctions};

#[test]
fn stream_parser_accumulates_chunks_and_finish_equals_batch_parse() {
    let library = load_validated_library();
    let mut parser = StreamParser::new(&library);
    assert_eq!(parser.source(), "");
    assert_eq!(parser.accumulated_source(), "");

    let first = parser.push("root = Stack([t])\nt = Te");
    assert_eq!(parser.source(), "root = Stack([t])\nt = Te");
    assert_eq!(parser.accumulated_source(), parser.source());
    assert!(
        first
            .program()
            .statements()
            .iter()
            .any(|statement| statement.name() == "root")
    );

    let second = parser.push("xt(\"A\")");
    let joined = "root = Stack([t])\nt = Text(\"A\")";
    assert_eq!(parser.source(), joined);
    assert_eq!(
        second
            .program()
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "t"]
    );
    assert!(!second.is_incomplete());
    assert!(!second.has_implicit_close());

    let finished = parser.finish();
    assert_eq!(finished, parse(joined, &library));
}

#[test]
fn streaming_surrogate_pair_escape_completes_across_chunks() {
    let library = load_validated_library();
    let mut parser = StreamParser::new(&library);
    let first = parser.push("root = Stack([t])\nt = Text(\"\\uD83");
    assert!(first.is_incomplete());
    assert_eq!(
        first
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some(r"\uD83")
    );
    let second = parser.push("D\\uDE00\")");
    assert!(!second.is_incomplete());
    assert_eq!(
        second
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("😀")
    );
    let joined = "root = Stack([t])\nt = Text(\"\\uD83D\\uDE00\")";
    assert_eq!(parser.finish(), parse(joined, &library));
}

#[test]
fn pending_tail_implicitly_closes_strings_escapes_and_brackets() {
    let library = load_validated_library();

    let mut string_parser = StreamParser::new(&library);
    let first = string_parser.push("root = Stack([t])\nt = Text(\"a");
    assert!(first.is_incomplete());
    assert!(first.has_implicit_close());
    assert_eq!(
        first
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("a")
    );

    let second = string_parser.push("\\");
    assert!(second.is_incomplete());
    assert!(second.has_implicit_close());
    assert_eq!(
        second
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("a\\")
    );
    let joined = "root = Stack([t])\nt = Text(\"a\\";
    assert_eq!(string_parser.finish(), parse(joined, &library));
    assert_eq!(
        parse(joined, &library)
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("a\\")
    );

    let mut bracket_parser = StreamParser::new(&library);
    let nested = bracket_parser.push("root = Stack([Text(\"A\")");
    assert!(nested.is_incomplete());
    assert!(nested.has_implicit_close());
    assert_eq!(
        nested
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("A")
    );
    let nested_joined = "root = Stack([Text(\"A\")";
    assert_eq!(bracket_parser.finish(), parse(nested_joined, &library));
}

fn root_text(node: &crabui::parser::Node) -> String {
    let crabui::parser::Node::Component(root) = node else {
        panic!("expected component root, got {node:?}");
    };
    let crabui::parser::Node::Array(children) = root.prop("children").expect("children prop")
    else {
        panic!("expected children array");
    };
    let crabui::parser::Node::Component(child) = &children[0] else {
        panic!("expected component child");
    };
    match child.prop("text") {
        Some(crabui::parser::Node::Value(crabui::value::Value::String(text))) => text.clone(),
        other => panic!("expected text prop, got {other:?}"),
    }
}

#[test]
fn pending_implicit_close_does_not_overwrite_completed_but_finish_redefinition_wins() {
    let library = load_validated_library();
    let mut parser = StreamParser::new(&library);
    let first = parser.push("root = Stack([t])\nt = Text(\"old\")\nu = Te");
    assert_eq!(
        first
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("old")
    );

    let second = parser.push("\nt = Text(\"new");
    assert!(second.has_implicit_close());
    assert_eq!(
        second
            .program()
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "t", "u"]
    );
    assert_eq!(
        second
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("old"),
        "pending implicit-close redefinition must not replace the completed statement"
    );

    let joined = "root = Stack([t])\nt = Text(\"old\")\nu = Te\nt = Text(\"new";
    let finished = parser.finish();
    assert_eq!(finished, parse(joined, &library));
    assert_eq!(
        finished.evaluated_tree().root().map(root_text).as_deref(),
        Some("new"),
        "finish applies implicit closing and lets the redefinition win"
    );
}

#[test]
fn late_fence_reconciles_the_completed_prefix_and_reparses_from_start() {
    let library = load_validated_library();
    let first_source = "root = Stack([Text(\"old\")])\nmore prose\n";
    let mut parser = StreamParser::new(&library);
    let first = parser.push(first_source);
    assert_eq!(
        first
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("old")
    );

    let second_source = "```openui\nroot = Stack([Text(\"B\")])\n```\n";
    let joined = format!("{first_source}{second_source}");
    let second = parser.push(second_source);
    assert_eq!(
        second
            .program()
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    assert_eq!(
        second
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("B")
    );
    assert_eq!(parser.finish(), parse(&joined, &library));
}

fn diagnostic_codes(snapshot: &crabui::ProgramSnapshot) -> Vec<(String, Option<String>)> {
    snapshot
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().to_owned(),
                diagnostic.statement_id().map(str::to_owned),
            )
        })
        .collect()
}

#[test]
fn streaming_surfaces_completed_scalar_checks_and_suppresses_pending_failures() {
    let library = load_validated_library();
    let mut parser = StreamParser::new(&library);

    let completed = parser.push("root = Stack([t])\nt = Text(123)\nu = Text(\"pending\")");
    let diagnostics = diagnostic_codes(completed.program());
    assert!(
        diagnostics
            .iter()
            .any(|(code, id)| code == "type-mismatch" && id.as_deref() == Some("t")),
        "completed scalar type mismatch should surface: {diagnostics:?}"
    );

    let mut pending_parser = StreamParser::new(&library);
    let pending = pending_parser.push("root = Stack([t])\nt = Text(123)");
    let pending_diagnostics = diagnostic_codes(pending.program());
    assert!(
        pending_diagnostics.is_empty(),
        "pending-tail diagnostics must be suppressed: {pending_diagnostics:?}"
    );
    let finished = pending_parser.finish();
    assert!(
        diagnostic_codes(&finished)
            .iter()
            .any(|(code, id)| code == "type-mismatch" && id.as_deref() == Some("t")),
        "finish reports pending-tail diagnostics: {:?}",
        diagnostic_codes(&finished)
    );
}

#[test]
fn streaming_defers_enum_function_and_unresolved_required_checks_until_finish() {
    let library = load_validated_library();
    let mut parser = StreamParser::new(&library);
    let snapshot = parser.push(
        "root = Stack([t, f, m])\nt = Tag(\"x\", \"purple\")\nf = @Upper(1)\nm = Metric(label, 1)\nu = Text(\"pending\")",
    );
    let diagnostics = diagnostic_codes(snapshot.program());
    assert!(
        diagnostics
            .iter()
            .all(|(code, id)| !(code == "type-mismatch" && id.as_deref() == Some("t"))),
        "enum mismatch must wait for finish: {diagnostics:?}"
    );
    assert!(
        diagnostics
            .iter()
            .all(|(code, id)| !(code == "type-mismatch" && id.as_deref() == Some("f"))),
        "function literal check must wait for finish: {diagnostics:?}"
    );
    assert!(
        diagnostics
            .iter()
            .all(|(code, id)| !(code == "null-required" && id.as_deref() == Some("m"))),
        "required error caused only by unresolved reference must wait: {diagnostics:?}"
    );

    let finished = parser.finish();
    let finished_diagnostics = diagnostic_codes(&finished);
    assert!(
        finished_diagnostics
            .iter()
            .any(|(code, id)| code == "type-mismatch" && id.as_deref() == Some("t")),
        "finish reports enum mismatch: {finished_diagnostics:?}"
    );
    assert!(
        finished_diagnostics
            .iter()
            .any(|(code, id)| code == "type-mismatch" && id.as_deref() == Some("f")),
        "finish reports function check: {finished_diagnostics:?}"
    );
    assert!(
        finished_diagnostics
            .iter()
            .any(|(code, id)| code == "null-required" && id.as_deref() == Some("m")),
        "finish reports unresolved required error: {finished_diagnostics:?}"
    );
}

#[test]
fn streaming_defers_no_root_and_parse_failed_until_finish() {
    let library = load_validated_library();

    let mut no_root_parser = StreamParser::new(&library);
    let snapshot = no_root_parser.push("t = Text(\"A\")\nnext = Text(\"B\")");
    assert!(
        snapshot
            .program()
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != "no-root"),
        "no-root waits for finish: {:?}",
        snapshot.program().diagnostics()
    );
    assert!(
        no_root_parser
            .finish()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == "no-root")
    );

    let mut prose_parser = StreamParser::new(&library);
    let prose = prose_parser.push("not a statement\nstill not");
    assert!(
        prose.program().diagnostics().is_empty(),
        "parse-failed waits for finish: {:?}",
        prose.program().diagnostics()
    );
    assert_eq!(
        diagnostic_codes(&prose_parser.finish()),
        vec![("parse-failed".to_owned(), None)]
    );
}

use crabui::Limits;
use crabui::parser::parse_with;

#[test]
fn source_byte_limit_latches_stream_and_finish_matches_batch() {
    let library = load_validated_library();
    let limits = Limits::default().with_max_source_bytes(24);
    let mut parser = StreamParser::with_limits(&library, &limits);

    let first = parser.push("root = Stack([])");
    assert!(
        first
            .program()
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded")
    );
    let second = parser.push("t = Text(\"A\")");
    assert!(second.program().statements().is_empty());
    assert_eq!(
        diagnostic_codes(second.program()),
        vec![("limit-exceeded".to_owned(), None)]
    );
    assert_eq!(parser.source(), "root = Stack([])");
    assert!(parser.source().len() <= limits.max_source_bytes());
    let latched_source = parser.source().to_owned();

    let third = parser.push("more text that must be ignored");
    assert_eq!(parser.source(), latched_source);
    assert_eq!(third.program(), second.program());

    let finished = parser.finish();
    let combined = "root = Stack([])t = Text(\"A\")";
    assert_eq!(finished, parse_with(combined, &library, &limits));
    assert_eq!(finished.statements().len(), 0);
    assert_eq!(
        diagnostic_codes(&finished),
        vec![("limit-exceeded".to_owned(), None)]
    );
}

#[test]
fn oversized_single_chunk_latches_without_copying_and_finish_matches_batch() {
    let library = load_validated_library();
    let limits = Limits::default();
    let max = limits.max_source_bytes();
    let mut parser = StreamParser::with_limits(&library, &limits);
    let oversized_chunk = "a".repeat(max + 1024 * 1024);

    let latched = parser.push(&oversized_chunk);
    assert_eq!(parser.source(), "");
    assert!(parser.source().len() <= max);
    assert!(latched.program().statements().is_empty());
    assert_eq!(
        diagnostic_codes(latched.program()),
        vec![("limit-exceeded".to_owned(), None)]
    );
    assert!(
        latched.program().diagnostics()[0]
            .message()
            .contains(&format!("limit of {max}"))
    );
    assert!(!latched.program().is_incomplete());

    let later = parser.push("root = Text(\"ignored\")");
    assert_eq!(parser.source(), "");
    assert_eq!(later, latched);

    let finished = parser.finish();
    let batch = parse_with(&oversized_chunk, &library, &limits);
    assert_eq!(finished, batch);
    assert_eq!(finished.is_incomplete(), batch.is_incomplete());
    assert_eq!(
        diagnostic_codes(&finished),
        vec![("limit-exceeded".to_owned(), None)]
    );
}

#[test]
fn statement_count_limit_latches_stream_and_finish_matches_batch() {
    let library = load_validated_library();
    let limits = Limits::default().with_max_statements(2);
    let mut parser = StreamParser::with_limits(&library, &limits);

    let first = parser.push("root = Stack([])\n");
    assert_eq!(first.program().statements().len(), 1);
    let second = parser.push("a = Text(\"A\")\n");
    assert_eq!(second.program().statements().len(), 2);
    let third = parser.push("b = Text(\"B\")\n");
    assert!(third.program().statements().is_empty());
    assert_eq!(
        diagnostic_codes(third.program()),
        vec![("limit-exceeded".to_owned(), None)]
    );
    let latched_source = parser.source().to_owned();

    let fourth = parser.push("c = Text(\"C\")\n");
    assert_eq!(parser.source(), latched_source);
    assert_eq!(fourth.program(), third.program());

    let finished = parser.finish();
    assert_eq!(finished, parse_with(&latched_source, &library, &limits));
    assert_eq!(finished.statements().len(), 0);
    assert_eq!(
        diagnostic_codes(&finished),
        vec![("limit-exceeded".to_owned(), None)]
    );
}

#[test]
fn streaming_nesting_limit_above_stack_ceiling_uses_effective_bound() {
    let library = load_validated_library();
    let limits = Limits::default().with_max_nesting_depth(10_000);
    let depth = 200usize;
    let source = format!(
        "root = Text(\"ok\")\ndeep = {}1{}\ntail = Text(\"x\")\n",
        "[".repeat(depth),
        "]".repeat(depth)
    );
    let mut parser = StreamParser::with_limits(&library, &limits);
    let snapshot = parser.push(&source);
    let streaming_diagnostic = snapshot
        .program()
        .diagnostics()
        .iter()
        .find(|diagnostic| {
            diagnostic.code() == "limit-exceeded" && diagnostic.statement_id() == Some("deep")
        })
        .expect("completed nesting limit diagnostic should surface");
    assert!(
        streaming_diagnostic
            .message()
            .contains("stack-safety ceiling of 128"),
        "streaming must report effective bound: {}",
        streaming_diagnostic.message()
    );
    assert!(!streaming_diagnostic.message().contains("10000"));

    let finished = parser.finish();
    assert_eq!(finished, parse_with(&source, &library, &limits));
    let completed_diagnostic = finished
        .diagnostics()
        .iter()
        .find(|diagnostic| {
            diagnostic.code() == "limit-exceeded" && diagnostic.statement_id() == Some("deep")
        })
        .expect("finished nesting limit diagnostic");
    assert!(
        completed_diagnostic
            .message()
            .contains("stack-safety ceiling of 128")
    );
}

#[test]
fn zero_limits_disable_streaming_bounds() {
    let library = load_validated_library();
    let limits = Limits::default()
        .with_max_source_bytes(0)
        .with_max_statements(0);
    let mut parser = StreamParser::with_limits(&library, &limits);
    let snapshot = parser.push("root = Stack([])\na = Text(\"A\")\nb = Text(\"B\")");
    assert_eq!(snapshot.program().statements().len(), 3);
    assert!(
        snapshot
            .program()
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded")
    );
    let source = parser.source().to_owned();
    assert_eq!(parser.finish(), parse_with(&source, &library, &limits));
}

#[test]
fn streaming_replaces_truncated_state_defaults_when_the_statement_grows() {
    let library = load_validated_library();
    let mut parser = StreamParser::new(&library);
    let first = parser.push("$name = \"Al");
    assert_eq!(
        first.program().state_defaults().get("$name"),
        Some(&crabui::value::Value::String("Al".to_owned()))
    );
    let second = parser.push("ice\"");
    assert_eq!(
        second.program().state_defaults().get("$name"),
        Some(&crabui::value::Value::String("Alice".to_owned()))
    );
    assert!(!second.has_implicit_close());
    let finished = parser.finish();
    assert_eq!(finished, parse("$name = \"Alice\"", &library));
}

#[test]
fn completed_nesting_limit_diagnostics_surface_during_streaming() {
    let library = load_validated_library();
    let limits = Limits::default().with_max_nesting_depth(2);
    let mut parser = StreamParser::with_limits(&library, &limits);
    let snapshot = parser.push("root = Text(\"ok\")\ndeep = [[[1]]]\ntail = Text(\"x\")");
    let diagnostics = diagnostic_codes(snapshot.program());
    assert!(
        diagnostics
            .iter()
            .any(|(code, id)| code == "limit-exceeded" && id.as_deref() == Some("deep")),
        "completed nesting limit diagnostic should surface: {diagnostics:?}"
    );
    let source = parser.source().to_owned();
    assert_eq!(parser.finish(), parse_with(&source, &library, &limits));
}

fn upper_functions() -> CustomFunctions {
    let mut functions = CustomFunctions::new();
    functions.insert("Upper", |args: &[crabui::value::Value]| match args {
        [crabui::value::Value::String(text)] => {
            Ok(crabui::value::Value::String(text.to_uppercase()))
        }
        _ => Err(CustomFunctionError::new("Upper expects one string")),
    });
    functions
}

#[test]
fn streaming_parser_uses_registered_custom_functions_in_preview_and_finish() {
    let library = load_validated_library();
    let functions = upper_functions();
    let source = "root = Stack([t])\nt = Text(@Upper(\"hi\"))\nu = Text(\"tail\")\n";

    let mut parser = StreamParser::with_functions(&library, &functions);
    let preview = parser.push(source);
    assert_eq!(
        preview
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("HI")
    );
    assert!(
        preview
            .program()
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );
    assert_eq!(
        parser.finish(),
        parse_with_functions(source, &library, &functions)
    );

    let mut limited =
        StreamParser::with_limits_and_functions(&library, &crabui::Limits::default(), &functions);
    let preview = limited.push(source);
    assert_eq!(
        preview
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("HI")
    );
    assert_eq!(
        limited.finish(),
        parse_with_functions(source, &library, &functions)
    );
}

#[test]
fn streaming_defers_custom_function_runtime_errors_until_finish() {
    let library = load_validated_library();
    let source = "root = Stack([t])\nt = Text(@Upper(\"hi\") == null ? \"null\" : \"value\")\nu = Text(\"tail\")\n";

    let mut error_functions = CustomFunctions::new();
    error_functions.insert(
        "Upper",
        |_args: &[crabui::value::Value]| -> Result<crabui::value::Value, CustomFunctionError> {
            Err(CustomFunctionError::new("host failure"))
        },
    );
    let mut error_parser = StreamParser::with_functions(&library, &error_functions);
    let preview = error_parser.push(source);
    assert_eq!(
        preview
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("null")
    );
    assert!(
        preview
            .program()
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR),
        "runtime-error must wait for finish: {:?}",
        preview.program().diagnostics()
    );
    let finished = error_parser.finish();
    assert_eq!(
        finished,
        parse_with_functions(source, &library, &error_functions)
    );
    let diagnostic = finished
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR)
        .expect("finish reports host function error");
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Runtime);
    assert_eq!(diagnostic.statement_id(), Some("t"));
    assert!(diagnostic.message().contains("host failure"));

    let mut invalid_functions = CustomFunctions::new();
    invalid_functions.insert("Upper", |_args: &[crabui::value::Value]| {
        Ok(crabui::value::Value::from_f64(42.0))
    });
    let mut invalid_parser = StreamParser::with_functions(&library, &invalid_functions);
    let preview = invalid_parser.push(source);
    assert_eq!(
        preview
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("null")
    );
    assert!(
        preview
            .program()
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR),
        "invalid return error must wait for finish: {:?}",
        preview.program().diagnostics()
    );
    let finished = invalid_parser.finish();
    assert_eq!(
        finished,
        parse_with_functions(source, &library, &invalid_functions)
    );
    assert!(
        finished
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR
                && diagnostic.source() == crabui::DiagnosticSource::Runtime),
        "finish reports invalid return runtime-error: {:?}",
        finished.diagnostics()
    );
}

#[test]
fn streaming_without_functions_keeps_empty_registry_behavior() {
    let library = load_validated_library();
    let source = "root = Stack([t])\nt = Text(@Upper(\"hi\") == null ? \"null\" : \"value\")\nu = Text(\"tail\")\n";

    let mut parser = StreamParser::new(&library);
    let preview = parser.push(source);
    assert_eq!(
        preview
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("null")
    );
    assert!(
        preview
            .program()
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );
    assert_eq!(parser.finish(), parse(source, &library));

    let mut parser = StreamParser::with_limits(&library, &crabui::Limits::default());
    let preview = parser.push(source);
    assert_eq!(
        preview
            .program()
            .evaluated_tree()
            .root()
            .map(root_text)
            .as_deref(),
        Some("null")
    );
    assert!(
        preview
            .program()
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );
    assert_eq!(parser.finish(), parse(source, &library));
}
