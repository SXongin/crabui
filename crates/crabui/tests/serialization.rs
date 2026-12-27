//! Public-API tests for canonical program serialization.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::parser::{ComponentInstance, Node};
use crabui::{parse, serialize, serialize_tree};

fn as_component(node: &Node) -> &ComponentInstance {
    match node {
        Node::Component(component) => component,
        other => panic!("expected component node, got {other:?}"),
    }
}

fn statement_names(snapshot: &crabui::ProgramSnapshot) -> Vec<&str> {
    snapshot
        .statements()
        .iter()
        .map(|statement| statement.name())
        .collect()
}

#[test]
fn roundtrip_tree_emits_entry_first_and_children_before_parents() {
    let library = load_validated_library();
    let source = "root = Stack([header, Card(\"Details\", [Text(\"Body\", \"body\"), Tag(\"new\", \"green\")])], \"column\")\nheader = Text(\"Title\", \"heading\")\n";
    let snapshot = parse(source, &library);
    let serialized = serialize(&snapshot, &library);
    assert!(
        serialized.starts_with("root = Stack("),
        "entry statement must come first: {serialized}"
    );

    let reparsed = parse(&serialized, &library);
    assert_eq!(
        statement_names(&reparsed),
        ["root", "header"],
        "serialized source: {serialized}"
    );
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    assert!(matches!(
        reparsed.evaluated_tree().root(),
        Some(Node::Component(component)) if component.component() == "Stack"
    ));

    let nested = parse(
        "root = Stack([card])\ncard = Card(\"C\", [leaf])\nleaf = Text(\"L\")\n",
        &library,
    );
    let nested_serialized = serialize(&nested, &library);
    let nested_reparsed = parse(&nested_serialized, &library);
    assert_eq!(
        statement_names(&nested_reparsed),
        ["root", "leaf", "card"],
        "children must precede parents after the entry: {nested_serialized}"
    );
    assert_eq!(
        nested_reparsed.evaluated_tree().root(),
        nested.evaluated_tree().root(),
        "serialized source: {nested_serialized}"
    );
    let root = as_component(nested_reparsed.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
}

#[test]
fn props_follow_schema_positions_with_null_fillers_and_trimmed_trailing_nulls() {
    let library = load_validated_library();
    let source = "$v = \"\"\nroot = Stack([field, other])\nfield = Input(\"q\", null, $v, null)\nother = Input(\"p\", \"Placeholder\", null)\n";
    let snapshot = parse(source, &library);
    let serialized = serialize(&snapshot, &library);

    assert!(
        serialized.contains("field = Input(\"q\", null, $v)"),
        "missing intermediate optional positions must be filled with null: {serialized}"
    );
    assert!(
        serialized.contains("other = Input(\"p\", \"Placeholder\")"),
        "trailing optional nulls must be trimmed: {serialized}"
    );
    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
}

#[test]
fn object_keys_are_unquoted_only_when_identifiers_and_quoted_safely() {
    let library = load_validated_library();
    let source = r#"$config = {valid: 1, "two words": 2, "0start": 3, "$dollar": 4, _ok: 5, "a-b": 6, "quote\"x": 7, "true": 8, "false": 9, "null": 10}
$v = ""
root = Stack([field])
field = Input("q", null, $v, {required: true, "max length": 5, "with \"quote\"": true})
"#;
    let snapshot = parse(source, &library);
    let serialized = serialize(&snapshot, &library);

    assert!(serialized.contains("valid: 1"), "{serialized}");
    assert!(serialized.contains("_ok: 5"), "{serialized}");
    assert!(serialized.contains("\"two words\": 2"), "{serialized}");
    assert!(serialized.contains("\"0start\": 3"), "{serialized}");
    assert!(serialized.contains("\"$dollar\": 4"), "{serialized}");
    assert!(serialized.contains("\"a-b\": 6"), "{serialized}");
    assert!(serialized.contains("\"quote\\\"x\": 7"), "{serialized}");
    assert!(serialized.contains("\"true\": 8"), "{serialized}");
    assert!(serialized.contains("\"false\": 9"), "{serialized}");
    assert!(serialized.contains("\"null\": 10"), "{serialized}");
    assert!(
        serialized.contains("required: true, \"max length\": 5, \"with \\\"quote\\\"\": true"),
        "{serialized}"
    );
    assert!(!serialized.contains("\"valid\":"), "{serialized}");
    assert!(!serialized.contains("\"_ok\":"), "{serialized}");

    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
}

#[test]
fn state_declarations_follow_component_statements_and_queries_and_mutations_are_omitted() {
    let library = load_validated_library();
    let source = "$status = \"open\"\nroot = Stack([count, Text($status)])\ncount = Text(@Count(tickets.rows) + \"\")\ntickets = Query(\"listTickets\", {status: $status}, {rows: [1, 2]})\nmutation = Mutation(\"createTicket\", {id: 7})\n";
    let snapshot = parse(source, &library);
    let serialized = serialize(&snapshot, &library);
    let lines: Vec<&str> = serialized.lines().collect();

    assert!(
        lines
            .first()
            .is_some_and(|line| line.starts_with("root = "))
    );
    assert!(lines.iter().any(|line| line.starts_with("count = ")));
    assert_eq!(lines.last(), Some(&"$status = \"open\""));
    let component_positions: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| !line.starts_with('$'))
        .map(|(index, _)| index)
        .collect();
    let state_position = lines
        .iter()
        .position(|line| line.starts_with('$'))
        .expect("state declaration line");
    assert!(
        component_positions
            .iter()
            .all(|index| *index < state_position)
    );
    assert!(!serialized.contains("Query("), "{serialized}");
    assert!(!serialized.contains("Mutation("), "{serialized}");
    assert!(!serialized.contains("tickets"), "{serialized}");
    assert!(!serialized.contains("mutation"), "{serialized}");

    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
}

#[test]
fn actions_preserve_builtins_custom_actions_contexts_and_plain_lists() {
    let library = load_validated_library();
    let source = r#"$m = 7
$n = 1
root = Stack([buttons, plain])
buttons = Button("Go", Action([@Set($n, 5), @Reset($m, $n), @Run(job), @ToAssistant("done", {order: 42, tags: ["rush"]}), @OpenUrl("https://example.com"), @CopyToClipboard("link")]))
plain = Button("Plain", [@Set($m, $n + 1), @ToAssistant("two")])
job = Query("runJob", {}, {ok: true})
"#;
    let snapshot = parse(source, &library);
    let serialized = serialize(&snapshot, &library);

    assert!(serialized.contains("@Set($n, 5)"), "{serialized}");
    assert!(serialized.contains("@Reset($m, $n)"), "{serialized}");
    assert!(serialized.contains("@Run(job)"), "{serialized}");
    assert!(
        serialized.contains("@ToAssistant(\"done\", {order: 42, tags: [\"rush\"]})"),
        "{serialized}"
    );
    assert!(
        serialized.contains("@OpenUrl(\"https://example.com\")"),
        "{serialized}"
    );
    assert!(
        serialized.contains("@CopyToClipboard(\"link\")"),
        "{serialized}"
    );
    assert!(
        serialized.contains("[@Set($m, 2), @ToAssistant(\"two\")]"),
        "a plain action list must stay a list: {serialized}"
    );
    assert!(!serialized.contains("Query("), "{serialized}");

    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
}

#[test]
fn values_scalars_arrays_objects_and_grouped_expressions_roundtrip() {
    let library = load_validated_library();
    let source = r#"$calc = 10 - (2 - 3)
root = Stack([Table([Col("math", [10 - (2 - 3), -(1 + 2), (1 + 2) * 3, 1 + 2 * 3, true ? "yes" : "no", !false, -("3"), "quote\"line\nnext\\tab\t\u0001héllo 😀"]), Col("data", [[], {}, {a: [true, false, null, 1e21, -1.5]}])])])
"#;
    let snapshot = parse(source, &library);
    let serialized = serialize(&snapshot, &library);

    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
    assert!(
        serialized.contains("$calc = 11"),
        "evaluated grouped expression state must round-trip: {serialized}"
    );
}

#[test]
fn empty_and_structural_no_root_programs_serialize_safely() {
    let library = load_validated_library();

    let empty = parse("  // nothing\n", &library);
    let serialized = serialize(&empty, &library);
    assert_eq!(serialized, "");
    let reparsed = parse(&serialized, &library);
    assert_eq!(reparsed.evaluated_tree(), empty.evaluated_tree());
    assert_eq!(reparsed.state_defaults(), empty.state_defaults());

    let no_root = parse("$only = 1\norphan = Text(\"x\")\n", &library);
    let serialized = serialize(&no_root, &library);
    assert_eq!(serialized, "$only = 1\n");
    let reparsed = parse(&serialized, &library);
    assert_eq!(reparsed.evaluated_tree().root(), None);
    assert_eq!(reparsed.state_defaults(), no_root.state_defaults());
}

#[test]
fn serialize_tree_matches_snapshot_serialize_and_inline_components_stay_inline() {
    let library = load_validated_library();
    let source = "root = Stack([Card(\"Inline\", [Text(\"A\")])])\n";
    let snapshot = parse(source, &library);
    let serialized = serialize(&snapshot, &library);
    assert_eq!(
        serialize_tree(
            snapshot.evaluated_tree(),
            snapshot.state_defaults(),
            &library
        ),
        serialized
    );
    assert_eq!(serialized.lines().count(), 1, "{serialized}");
    assert!(
        serialized.contains("Card(\"Inline\", [Text(\"A\")])"),
        "{serialized}"
    );
    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root()
    );
}

#[test]
fn empty_and_nested_action_wrappers_roundtrip() {
    let library = load_validated_library();
    let source = "$x = 1\nroot = Stack([empty, nested, reset, runState])\nempty = Button(\"E\", Action([]))\nnested = Button(\"N\", Action([Action([@Set($x, null), @ToAssistant(\"x\", false)])]))\nreset = Button(\"R\", @Reset($x, $x))\n$items = Query(\"list\", {}, {})\nrunState = Button(\"Run\", @Run($items))\n";
    let snapshot = parse(source, &library);
    let serialized = serialize(&snapshot, &library);
    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());
}
