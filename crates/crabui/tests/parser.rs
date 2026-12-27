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
fn single_quoted_strings_do_not_shield_fence_lines_per_language_md() {
    // language.md §1.2: "Inside a fence, backtick runs inside double-quoted
    // strings do not close it. Single-quoted strings do not shield them."
    let library = load_validated_library();
    let source = "```openui\nroot = Stack([Text('before\n```\nafter')])\n```\n";
    let snapshot = parse(source, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let child = as_component(&root.children()[0]);
    assert_eq!(
        child.prop("text"),
        Some(&Node::Value(Value::String("before".to_owned())))
    );
}

#[test]
fn double_quote_inside_single_quoted_string_does_not_shield_closing_fence() {
    let library = load_validated_library();
    let source = r#"```openui
root = Stack([Text('say "')])
```
noise = 1
"#;
    let snapshot = parse(source, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"],
        "only the fenced program should be parsed"
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let child = as_component(&root.children()[0]);
    assert_eq!(
        child.prop("text"),
        Some(&Node::Value(Value::String("say \"".to_owned())))
    );
}

#[test]
fn fence_scanner_tracks_both_quote_kinds_and_escapes() {
    let library = load_validated_library();

    let double_with_single =
        "```openui\nroot = Stack([Text(\"it's\n```\nstill text\")])\n```\nnoise = 1\n";
    let snapshot = parse(double_with_single, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let child = as_component(&root.children()[0]);
    assert_eq!(
        child.prop("text"),
        Some(&Node::Value(Value::String(
            "it's\n```\nstill text".to_owned()
        )))
    );

    let escaped_single = r#"```openui
root = Stack([Text('it\'s "ok"')])
```
noise = 1
"#;
    let snapshot = parse(escaped_single, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let child = as_component(&root.children()[0]);
    assert_eq!(
        child.prop("text"),
        Some(&Node::Value(Value::String("it's \"ok\"".to_owned())))
    );

    let escaped_double = r#"```openui
root = Stack([Text("it's \"quoted\"")])
```
noise = 1
"#;
    let snapshot = parse(escaped_double, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let child = as_component(&root.children()[0]);
    assert_eq!(
        child.prop("text"),
        Some(&Node::Value(Value::String("it's \"quoted\"".to_owned())))
    );
}

#[test]
fn multiline_double_quoted_strings_shield_fence_lines() {
    let library = load_validated_library();
    let source = "```openui\nroot = Stack([Text(\"before\n```\nafter\")])\n```\n";
    let snapshot = parse(source, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let child = as_component(&root.children()[0]);
    assert_eq!(
        child.prop("text"),
        Some(&Node::Value(Value::String("before\n```\nafter".to_owned())))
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

use crabui::Limits;
use crabui::diagnostics::DiagnosticSeverity;
use crabui::parser::{EvaluatedTree, InstancePath, Node, parse_with};
use crabui::value::{Object, Value};

fn as_component(node: &Node) -> &crabui::parser::ComponentInstance {
    match node {
        Node::Component(component) => component,
        other => panic!("expected component node, got {other:?}"),
    }
}

#[test]
fn double_quoted_unicode_escapes_decode_json_surrogate_pairs_and_replace_lone_surrogates() {
    let library = load_validated_library();
    let cases = [
        (r#"root = Text("\uD83D\uDE00")"#, "😀"),
        (r#"root = Text("a\uD83D\uDE00b\u0041c")"#, "a😀bAc"),
        (r#"root = Text("\uD83D\uDE00\uD83D\uDE00")"#, "😀😀"),
        (r#"root = Text("\uD83Dx")"#, "\u{FFFD}x"),
        (r#"root = Text("\uDE00x")"#, "\u{FFFD}x"),
        (r#"root = Text("\uD83D\u0041")"#, "\u{FFFD}A"),
        (r#"root = Text("\uD83D\uD83D")"#, "\u{FFFD}\u{FFFD}"),
        (r#"root = Text("\u12")"#, r"\u12"),
        (r#"root = Text("\uZZZZ")"#, r"\uZZZZ"),
        (r#"root = Text("\uD83D\u12")"#, "\u{FFFD}\\u12"),
        (r#"root = Text('\uD83D\uDE00')"#, "uD83DuDE00"),
    ];
    for (source, expected) in cases {
        let snapshot = parse(source, &library);
        let root = as_component(snapshot.evaluated_tree().root().expect("root"));
        let text = root.prop("text").expect("text prop");
        assert_eq!(
            text,
            &Node::Value(Value::String(expected.to_owned())),
            "source {source:?}"
        );
    }
}

#[test]
fn evaluated_tree_exposes_ordered_props_children_and_deterministic_paths() {
    let library = load_validated_library();
    let source = "root = Stack([t])\nt = Text(\"Hi\")\n";
    let snapshot = parse(source, &library);

    assert_eq!(snapshot.entry(), Some("root"));
    let tree: &EvaluatedTree = snapshot.evaluated_tree();
    let root = as_component(tree.root().expect("root node"));
    assert_eq!(root.component(), "Stack");
    assert_eq!(root.path().as_str(), "root");
    assert_eq!(
        root.props()
            .iter()
            .map(|prop| prop.name())
            .collect::<Vec<_>>(),
        ["children"]
    );
    assert_eq!(root.children().len(), 1);

    let child = as_component(&root.children()[0]);
    assert_eq!(child.component(), "Text");
    assert_eq!(child.path().as_str(), "root.children[0]");
    let text = child.prop("text").expect("text prop");
    assert_eq!(text, &Node::Value(Value::String("Hi".to_owned())));

    let parsed_path: InstancePath = "root.children[0]".parse().expect("instance path");
    assert_eq!(&parsed_path, child.path());
    assert_eq!(parsed_path.to_string(), "root.children[0]");
}

#[test]
fn state_defaults_record_declarations_and_undeclared_reads() {
    let library = load_validated_library();

    let declared = parse("$tab = \"a\"\n$dark = false\nroot = Stack([])\n", &library);
    let state: &Object = declared.state_defaults();
    assert_eq!(state.get("$tab"), Some(&Value::String("a".to_owned())));
    assert_eq!(state.get("$dark"), Some(&Value::Bool(false)));

    let undeclared = parse("root = Stack([Text($name)])\n", &library);
    assert_eq!(undeclared.state_defaults().get("$name"), Some(&Value::Null));
}

#[test]
fn entry_uses_root_then_root_component_fallback_with_no_root_severity() {
    let library = load_validated_library();

    let fallback = parse(
        "page = Stack([title])\ntitle = Text(\"Orders\")\n",
        &library,
    );
    assert_eq!(fallback.entry(), Some("page"));
    assert_eq!(
        as_component(fallback.evaluated_tree().root().expect("root")).component(),
        "Stack"
    );
    let no_root = fallback
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::NO_ROOT)
        .expect("fallback no-root diagnostic");
    assert_eq!(no_root.severity(), Some(DiagnosticSeverity::Warning));
    assert_eq!(no_root.source(), DiagnosticSource::Parser);

    let missing_root = parse("title = Text(\"Orders\")\n", &library);
    assert_eq!(missing_root.entry(), None);
    assert!(missing_root.evaluated_tree().root().is_none());
    let fatal = missing_root
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::NO_ROOT)
        .expect("fatal no-root diagnostic");
    assert_eq!(fatal.severity(), None);

    let non_component_root = parse("root = \"hello\"\n", &library);
    assert_eq!(non_component_root.entry(), Some("root"));
    assert!(non_component_root.evaluated_tree().root().is_none());
    assert!(
        non_component_root
            .diagnostics()
            .iter()
            .any(
                |diagnostic| diagnostic.code() == codes::NO_ROOT && diagnostic.severity().is_none()
            )
    );
}

#[test]
fn unresolved_and_orphans_follow_references_and_cycles() {
    let library = load_validated_library();

    let cycle = parse(
        "root = Stack([a])\na = Card(\"A\", [b])\nb = Card(\"B\", [a])\n",
        &library,
    );
    assert_eq!(cycle.unresolved(), ["a"]);
    assert!(cycle.orphans().is_empty());
    let root = as_component(cycle.evaluated_tree().root().expect("root"));
    let a = as_component(&root.children()[0]);
    assert_eq!(a.component(), "Card");
    let b = as_component(&a.children()[0]);
    assert_eq!(b.component(), "Card");
    assert!(b.children().is_empty());

    let missing_root = parse("root = main\nother = Stack([Text(\"x\")])\n", &library);
    assert_eq!(missing_root.unresolved(), ["main"]);
    assert_eq!(missing_root.orphans(), ["other"]);
    assert!(missing_root.evaluated_tree().root().is_none());

    let no_entry = parse("title = Text(\"Orders\")\n", &library);
    assert!(no_entry.unresolved().is_empty());
    assert!(no_entry.orphans().is_empty());
}

#[test]
fn duplicate_names_resolve_later_definition_wins_and_binding_props_keep_metadata() {
    let library = load_validated_library();
    let duplicate = parse(
        "root = Stack([t])\nt = Text(\"first\")\nt = Text(\"second\")\n",
        &library,
    );
    assert_eq!(
        duplicate
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "t", "t"]
    );
    let root = as_component(duplicate.evaluated_tree().root().expect("root"));
    let child = as_component(&root.children()[0]);
    assert_eq!(
        child.prop("text"),
        Some(&Node::Value(Value::String("second".to_owned())))
    );

    let binding = parse(
        "$query = \"\"\nroot = Stack([search])\nsearch = Input(\"search\", \"Search\", $query)\n",
        &library,
    );
    let root = as_component(binding.evaluated_tree().root().expect("root"));
    let input = as_component(&root.children()[0]);
    match input.prop("value").expect("binding prop") {
        Node::Binding(binding) => assert_eq!(binding.name(), "$query"),
        other => panic!("expected binding node, got {other:?}"),
    }
    assert_eq!(
        binding.state_defaults().get("$query"),
        Some(&Value::String(String::new()))
    );
}

#[test]
fn incomplete_reports_unclosed_strings_and_brackets() {
    let library = load_validated_library();
    assert!(parse("root = Stack([t])\nt = Text(\"a", &library).is_incomplete());
    assert!(parse("root = Stack([t]\n", &library).is_incomplete());
    assert!(!parse("root = Stack([t])\nt = Text(\"a\")\n", &library).is_incomplete());
}

#[test]
fn source_preparation_maps_spans_to_winning_content_when_context_repeats_it() {
    let library = load_validated_library();
    let program = "root = Stack([a])\na = Text(\"A\")";
    let marked = format!("]]>openui:content\n{program}\n]]>openui:context\n{program}\n");
    let context_marker = marked.find("]]>openui:context").expect("context marker");

    let snapshot = parse(&marked, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "a"]
    );
    let root_span = snapshot.statements()[0].span();
    let a_span = snapshot.statements()[1].span();
    assert!(root_span.end() <= context_marker);
    assert!(a_span.end() <= context_marker);
    assert_eq!(
        &marked[root_span.start()..root_span.end()],
        "root = Stack([a])"
    );
    assert_eq!(&marked[a_span.start()..a_span.end()], "a = Text(\"A\")");
}

#[test]
fn source_preparation_handles_crlf_midline_content_markers_and_repeated_context() {
    let library = load_validated_library();
    let program = "root = Text(\"ok\")";
    let marked = format!(
        "ignored = Text(\"old\")]]>openui:content\r\n{program}\r\n]]>openui:context\r\n{program}\r\n"
    );
    let content_marker_end =
        marked.find("]]>openui:content").expect("content marker") + "]]>openui:content".len();
    let context_marker = marked.find("]]>openui:context").expect("context marker");

    let snapshot = parse(&marked, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    let root_span = snapshot.statements()[0].span();
    assert!(root_span.start() >= content_marker_end);
    assert!(root_span.end() <= context_marker);
    assert_eq!(
        &marked[root_span.start()..root_span.end()],
        "root = Text(\"ok\")"
    );
}

#[test]
fn source_byte_limit_is_fatal_and_zero_disables_it() {
    let library = load_validated_library();
    let source = "root = Stack([])";

    let allowed = parse_with(
        source,
        &library,
        &Limits::default().with_max_source_bytes(source.len()),
    );
    assert_eq!(allowed.statements().len(), 1);
    assert!(
        allowed
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::LIMIT_EXCEEDED)
    );

    let exceeded = parse_with(
        source,
        &library,
        &Limits::default().with_max_source_bytes(source.len() - 1),
    );
    assert!(exceeded.statements().is_empty());
    assert!(exceeded.evaluated_tree().root().is_none());
    assert_eq!(exceeded.diagnostics().len(), 1);
    let diagnostic = &exceeded.diagnostics()[0];
    assert_eq!(diagnostic.source(), DiagnosticSource::Parser);
    assert_eq!(diagnostic.code(), codes::LIMIT_EXCEEDED);
    assert_eq!(diagnostic.severity(), None);

    let disabled = parse_with(
        source,
        &library,
        &Limits::default().with_max_source_bytes(0),
    );
    assert_eq!(disabled.statements().len(), 1);
    assert!(
        disabled
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::LIMIT_EXCEEDED)
    );
}

#[test]
fn statement_count_limit_is_fatal_and_zero_disables_it() {
    let library = load_validated_library();
    let source = "a = Text(\"a\")\nb = Text(\"b\")\nc = Text(\"c\")\n";

    let allowed = parse_with(source, &library, &Limits::default().with_max_statements(3));
    assert_eq!(allowed.statements().len(), 3);
    assert!(
        allowed
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::LIMIT_EXCEEDED)
    );

    let exceeded = parse_with(source, &library, &Limits::default().with_max_statements(2));
    assert!(exceeded.statements().is_empty());
    assert!(exceeded.evaluated_tree().root().is_none());
    assert_eq!(exceeded.diagnostics().len(), 1);
    assert_eq!(exceeded.diagnostics()[0].code(), codes::LIMIT_EXCEEDED);
    assert_eq!(exceeded.diagnostics()[0].source(), DiagnosticSource::Parser);
    assert_eq!(exceeded.diagnostics()[0].severity(), None);

    let disabled = parse_with(source, &library, &Limits::default().with_max_statements(0));
    assert_eq!(disabled.statements().len(), 3);
    assert!(
        disabled
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::LIMIT_EXCEEDED)
    );
}

#[test]
fn nesting_depth_limit_drops_only_the_offending_statement() {
    let library = load_validated_library();
    let source = "root = Text(\"ok\")\ndeep = [[[1]]]\n";

    let limited = parse_with(
        source,
        &library,
        &Limits::default().with_max_nesting_depth(2),
    );
    assert_eq!(
        limited
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    let limit_diagnostic = limited
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        .expect("nesting limit diagnostic");
    assert_eq!(limit_diagnostic.statement_id(), Some("deep"));
    assert_eq!(limit_diagnostic.source(), DiagnosticSource::Parser);
    assert_eq!(limit_diagnostic.severity(), None);
    assert!(
        limit_diagnostic.message().contains("limit of 2"),
        "configured limit must be reported: {}",
        limit_diagnostic.message()
    );
    let root = as_component(limited.evaluated_tree().root().expect("root"));
    assert_eq!(root.component(), "Text");

    let allowed = parse_with(
        source,
        &library,
        &Limits::default().with_max_nesting_depth(3),
    );
    assert_eq!(allowed.statements().len(), 2);
    assert!(
        allowed
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::LIMIT_EXCEEDED)
    );

    let disabled = parse_with(
        source,
        &library,
        &Limits::default().with_max_nesting_depth(0),
    );
    assert_eq!(disabled.statements().len(), 2);
    assert!(
        disabled
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::LIMIT_EXCEEDED)
    );
}

#[test]
fn statement_boundaries_treat_multiline_ternary_string_branches_as_complete() {
    let library = load_validated_library();
    let source = "$n = 0\nroot = Stack([Text(s)])\ns = $n > 0\n  ? \"some\"\n  : \"none\"\nt = Text(\"x\")\n";
    let snapshot = parse(source, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["$n", "root", "s", "t"]
    );
    let span = snapshot.statements()[2].span();
    assert_eq!(
        &source[span.start()..span.end()],
        "s = $n > 0\n  ? \"some\"\n  : \"none\""
    );
}

#[test]
fn source_preparation_accepts_host_marker_lines_and_ignores_inline_backticks() {
    let library = load_validated_library();
    let marked = "]]>openui:content?library=fixtures%401.0.0\nroot = Stack([t])\nt = Text(\"Hi\")\n]]>openui:context\n{\"x\":1}\n]]>openui:end\n";
    let snapshot = parse(marked, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "t"]
    );
    let root_span = snapshot.statements()[0].span();
    assert_eq!(
        &marked[root_span.start()..root_span.end()],
        "root = Stack([t])"
    );
    let might_be_a_fence = "prose with ``` inline backticks\nroot = Stack([])\n";
    let snapshot = parse(might_be_a_fence, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
}

#[test]
fn reserved_builtin_calls_without_at_parse_as_references_and_drop_arguments() {
    let library = load_validated_library();
    for source in [
        "root = Stack([t])\nt = Count(1)\n",
        "root = Stack([t])\nt = Count(1, 2,)\n",
    ] {
        let snapshot = parse(source, &library);
        assert_eq!(
            snapshot
                .statements()
                .iter()
                .map(|statement| statement.name())
                .collect::<Vec<_>>(),
            ["root", "t"]
        );
        assert_eq!(snapshot.unresolved(), ["Count"]);
        let root = as_component(snapshot.evaluated_tree().root().expect("root"));
        assert!(root.children().is_empty());
        assert_eq!(root.prop("children"), Some(&Node::Array(Vec::new())));
    }
}

#[test]
fn long_prefix_operator_chains_are_depth_capped_without_aborting() {
    let library = load_validated_library();
    let mut source = String::from("root = Text(\"ok\")\ns = ");
    for _ in 0..200_000 {
        source.push('-');
    }
    let snapshot = parse(&source, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    assert_eq!(root.component(), "Text");
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        .expect("limit diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("s"));
    assert_eq!(diagnostic.source(), DiagnosticSource::Parser);
    assert!(diagnostic.message().contains("limit of 64"));
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::PARSE_EXCEPTION)
    );
}

#[test]
fn long_binary_operator_chains_are_depth_capped_without_aborting() {
    let library = load_validated_library();
    let mut source = String::from("root = Text(\"ok\")\ns = ");
    for _ in 0..100_000 {
        source.push_str("1+");
    }
    source.push('1');
    let snapshot = parse(&source, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        .expect("limit diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("s"));
    assert!(diagnostic.message().contains("limit of 64"));
    assert!(snapshot.evaluated_tree().root().is_some());
}

#[test]
fn long_statement_reference_chains_evaluate_without_stack_overflow() {
    let library = load_validated_library();
    let mut source = String::from("root = Stack([a4094])\n");
    for index in 0..=4094 {
        if index == 0 {
            source.push_str("a0 = Text(\"x\")\n");
        } else {
            source.push_str(&format!("a{index} = Stack([a{}])\n", index - 1));
        }
    }
    let snapshot = parse(&source, &library);
    assert_eq!(snapshot.statements().len(), 4096);
    assert!(snapshot.evaluated_tree().root().is_some());
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::PARSE_EXCEPTION)
    );
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        .expect("limit diagnostic");
    assert!(
        diagnostic.message().contains("limit of 64"),
        "configured reference nesting bound must be reported: {}",
        diagnostic.message()
    );
}

#[test]
fn long_postfix_chains_are_depth_capped_without_aborting() {
    let library = load_validated_library();
    let mut source = String::from("root = Text(\"ok\")\ns = a");
    for _ in 0..100_000 {
        source.push_str(".b");
    }
    let snapshot = parse(&source, &library);
    assert_eq!(
        snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        .expect("limit diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("s"));
    assert!(snapshot.evaluated_tree().root().is_some());
}

#[test]
fn zero_configured_nesting_limit_allows_depth_above_default_and_reports_stack_ceiling() {
    let library = load_validated_library();
    let depth = 100usize;
    let nested = format!(
        "root = Text(\"ok\")\ndeep = {}1{}
",
        "[".repeat(depth),
        "]".repeat(depth)
    );

    let default_snapshot = parse(&nested, &library);
    let default_diagnostic = default_snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        .expect("default nesting limit diagnostic");
    assert!(default_diagnostic.message().contains("limit of 64"));
    assert_eq!(
        default_snapshot
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );

    let disabled = parse_with(
        &nested,
        &library,
        &Limits::default().with_max_nesting_depth(0),
    );
    assert_eq!(
        disabled
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "deep"]
    );
    assert!(
        disabled
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::LIMIT_EXCEEDED)
    );

    let extreme_depth = 150usize;
    let extreme = format!(
        "root = Text(\"ok\")\ndeep = {}1{}\n",
        "[".repeat(extreme_depth),
        "]".repeat(extreme_depth)
    );
    let capped = parse_with(
        &extreme,
        &library,
        &Limits::default().with_max_nesting_depth(0),
    );
    let diagnostic = capped
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        .expect("stack-safety ceiling diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("deep"));
    assert!(
        diagnostic.message().contains("stack-safety ceiling of 128"),
        "truthful ceiling must be reported: {}",
        diagnostic.message()
    );
    assert!(!diagnostic.message().contains("limit of 0"));
    assert_eq!(
        capped
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root"]
    );
    assert!(capped.evaluated_tree().root().is_some());
}

#[test]
fn configured_nesting_limit_above_stack_ceiling_is_clamped_and_reports_effective_bound() {
    let library = load_validated_library();
    let limits = Limits::default().with_max_nesting_depth(10_000);
    let depth = 10_000usize;
    for (open, close) in [("[", "]"), ("(", ")")] {
        let source = format!(
            "root = Text(\"ok\")\ndeep = {}1{}\n",
            open.repeat(depth),
            close.repeat(depth)
        );
        assert!(source.len() <= Limits::default().max_source_bytes());
        let snapshot = parse_with(&source, &library, &limits);
        assert_eq!(
            snapshot
                .statements()
                .iter()
                .map(|statement| statement.name())
                .collect::<Vec<_>>(),
            ["root"]
        );
        let root = as_component(snapshot.evaluated_tree().root().expect("root"));
        assert_eq!(root.component(), "Text");
        let diagnostic = snapshot
            .diagnostics()
            .iter()
            .find(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
            .expect("stack-safety ceiling diagnostic");
        assert_eq!(diagnostic.statement_id(), Some("deep"));
        assert_eq!(diagnostic.source(), DiagnosticSource::Parser);
        assert_eq!(diagnostic.severity(), None);
        assert!(
            diagnostic.message().contains("stack-safety ceiling of 128"),
            "configured limit above ceiling must report effective bound: {}",
            diagnostic.message()
        );
        assert!(!diagnostic.message().contains("10000"));
        assert!(
            snapshot
                .diagnostics()
                .iter()
                .all(|diagnostic| diagnostic.code() != codes::PARSE_EXCEPTION)
        );
    }
}

#[test]
fn zero_configured_reference_limit_reports_stack_safety_ceiling() {
    let library = load_validated_library();
    let mut source = String::from("root = Stack([a1099])\n");
    for index in 0..=1099 {
        if index == 0 {
            source.push_str("a0 = Text(\"x\")\n");
        } else {
            source.push_str(&format!("a{index} = Stack([a{}])\n", index - 1));
        }
    }
    let snapshot = parse_with(
        &source,
        &library,
        &Limits::default().with_max_nesting_depth(0),
    );
    assert_eq!(snapshot.statements().len(), 1_101);
    assert!(snapshot.evaluated_tree().root().is_some());
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        .expect("stack-safety ceiling diagnostic");
    assert!(
        diagnostic.message().contains("stack-safety ceiling of 256"),
        "truthful ceiling must be reported: {}",
        diagnostic.message()
    );
    assert!(!diagnostic.message().contains("limit of 0"));
    assert!(!diagnostic.message().contains("limit of 128"));
}
