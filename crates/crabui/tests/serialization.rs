//! Public-API tests for canonical program serialization.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::parser::{ComponentInstance, EvaluatedTree, Node};
use crabui::value::{Object, Value};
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

fn collect_component_paths(node: &Node, paths: &mut Vec<String>) {
    match node {
        Node::Component(component) => {
            paths.push(component.path().as_str().to_owned());
            for prop in component.props() {
                collect_component_paths(prop.value(), paths);
            }
        }
        Node::Array(items) => {
            for item in items {
                collect_component_paths(item, paths);
            }
        }
        Node::Object(entries) => {
            for (_, value) in entries {
                collect_component_paths(value, paths);
            }
        }
        Node::Action(action) => {
            for call in action.calls() {
                for argument in call.args() {
                    collect_component_paths(argument, paths);
                }
            }
        }
        Node::Value(_) | Node::Binding(_) => {}
        _ => {}
    }
}

fn assert_unique_component_paths(snapshot: &crabui::ProgramSnapshot) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(root) = snapshot.evaluated_tree().root() {
        collect_component_paths(root, &mut paths);
    }
    let unique: std::collections::HashSet<&str> = paths.iter().map(String::as_str).collect();
    assert_eq!(
        paths.len(),
        unique.len(),
        "duplicate instance paths: {paths:?}"
    );
    paths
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

#[test]
fn each_unrolled_named_components_with_different_props_get_distinct_statements() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crabui::parser::{CustomFunctionError, CustomFunctions, parse_with_functions};
    use crabui::value::Value;

    let library = load_validated_library();
    let counter = Arc::new(AtomicUsize::new(0));
    let mut functions = CustomFunctions::new();
    let function_counter = Arc::clone(&counter);
    functions.insert(
        "Upper",
        move |_args: &[Value]| -> Result<Value, CustomFunctionError> {
            let index = function_counter.fetch_add(1, Ordering::SeqCst);
            Ok(Value::String(format!("v{index}")))
        },
    );
    let source =
        "items = [1, 2]\ncard = Text(@Upper(\"x\"))\nroot = Stack(@Each(items, \"item\", card))\n";
    let snapshot = parse_with_functions(source, &library, &functions);
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 2);
    let first = as_component(&root.children()[0]);
    let second = as_component(&root.children()[1]);
    assert_eq!(
        first.prop("text"),
        Some(&Node::Value(Value::String("v0".to_owned())))
    );
    assert_eq!(
        second.prop("text"),
        Some(&Node::Value(Value::String("v1".to_owned())))
    );
    assert_eq!(counter.load(Ordering::SeqCst), 2);

    let serialized = serialize(&snapshot, &library);
    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    assert_eq!(reparsed.state_defaults(), snapshot.state_defaults());

    let names: Vec<&str> = reparsed
        .statements()
        .iter()
        .map(|statement| statement.name())
        .collect();
    assert_eq!(names.len(), 3, "serialized source: {serialized}");
    assert_eq!(names[0], "root", "serialized source: {serialized}");
    let unique: std::collections::HashSet<&str> = names.iter().copied().collect();
    assert_eq!(unique.len(), names.len(), "serialized source: {serialized}");
    assert!(
        names.iter().all(|name| {
            let mut chars = name.chars();
            chars
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
                && chars.all(|character| character.is_ascii_alphanumeric() || character == '_')
        }),
        "all statement names must be valid identifiers: {serialized}"
    );
}

#[test]
fn same_named_component_referenced_twice_identically_roundtrips() {
    let library = load_validated_library();
    let source = "root = Stack([card, card])\ncard = Text(\"same\")\n";
    let snapshot = parse(source, &library);
    let serialized = serialize(&snapshot, &library);
    assert_eq!(
        serialized,
        "root = Stack([card, card])\ncard = Text(\"same\")\n"
    );
    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root()
    );
    assert_eq!(
        reparsed
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "card"]
    );

    let each_source =
        "items = [1, 2]\ncard = Text(\"same\")\nroot = Stack(@Each(items, \"item\", card))\n";
    let each_snapshot = parse(each_source, &library);
    let each_serialized = serialize(&each_snapshot, &library);
    assert_eq!(
        each_serialized,
        "root = Stack([card, card])\ncard = Text(\"same\")\n"
    );
    let each_reparsed = parse(&each_serialized, &library);
    assert_eq!(
        each_reparsed.evaluated_tree().root(),
        each_snapshot.evaluated_tree().root(),
        "serialized source: {each_serialized}"
    );
    assert_eq!(
        each_reparsed
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "card"]
    );
}

#[test]
fn fresh_statement_names_avoid_existing_component_names() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crabui::parser::{CustomFunctionError, CustomFunctions, parse_with_functions};
    use crabui::value::Value;

    let library = load_validated_library();
    let counter = Arc::new(AtomicUsize::new(0));
    let mut functions = CustomFunctions::new();
    let function_counter = Arc::clone(&counter);
    functions.insert(
        "Upper",
        move |_args: &[Value]| -> Result<Value, CustomFunctionError> {
            let index = function_counter.fetch_add(1, Ordering::SeqCst);
            Ok(Value::String(format!("v{index}")))
        },
    );
    let source = r#"items = [1, 2]
card = Text(@Upper("x"))
card_2 = Text("existing")
holder = Stack(@Each(items, "item", card))
root = Stack([holder, card_2])
"#;
    let snapshot = parse_with_functions(source, &library, &functions);
    let serialized = serialize(&snapshot, &library);
    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );

    let names: Vec<&str> = reparsed
        .statements()
        .iter()
        .map(|statement| statement.name())
        .collect();
    let unique: std::collections::HashSet<&str> = names.iter().copied().collect();
    assert_eq!(unique.len(), names.len(), "serialized source: {serialized}");
    assert!(names.contains(&"card"), "serialized source: {serialized}");
    assert!(
        names.contains(&"card_2"),
        "existing component name must stay intact: {serialized}"
    );
    assert!(
        names
            .iter()
            .any(|name| name.starts_with("card_") && *name != "card_2"),
        "distinct instance must get a fresh non-colliding name: {serialized}"
    );
}

#[test]
fn object_entries_with_distinct_named_components_preserve_paths_origins_and_roundtrip() {
    let library = load_validated_library();
    let source = "left = Text(\"L\")\nright = Text(\"R\")\nroot = Table([Col(\"h\", [{a: left, b: right}])])\n";
    let snapshot = parse(source, &library);
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let columns = match root.prop("columns").expect("columns prop") {
        Node::Array(columns) => columns,
        other => panic!("expected columns array, got {other:?}"),
    };
    let col = as_component(&columns[0]);
    let data = match col.prop("data").expect("data prop") {
        Node::Array(data) => data,
        other => panic!("expected data array, got {other:?}"),
    };
    let entries = match &data[0] {
        Node::Object(entries) => entries,
        other => panic!("expected object entry, got {other:?}"),
    };
    let left = as_component(&entries[0].1);
    let right = as_component(&entries[1].1);
    assert_eq!(left.path().as_str(), "root.columns[0].data[0].entries[0]");
    assert_eq!(right.path().as_str(), "root.columns[0].data[0].entries[1]");
    assert_ne!(left.path(), right.path());

    let serialized = serialize(&snapshot, &library);
    assert!(
        serialized.contains("{a: left, b: right}"),
        "object entries must keep their distinct statement references: {serialized}"
    );
    assert!(!serialized.contains("right_2"), "{serialized}");
    let reparsed = parse(&serialized, &library);
    assert_eq!(
        statement_names(&reparsed),
        ["root", "left", "right"],
        "serialized source: {serialized}"
    );
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
}

#[test]
fn nested_objects_arrays_and_each_keep_component_paths_unique_and_roundtrip() {
    let library = load_validated_library();
    let source = r#"items = [1, 2]
left = Text("L")
right = Text("R")
top = Text("T")
card = Text("Card")
root = Table([Col("mixed", [{outer: {a: left, b: right}, list: [top, left]}, @Each(items, "item", {card: card, right: right})])])
"#;
    let snapshot = parse(source, &library);
    let paths = assert_unique_component_paths(&snapshot);
    assert_eq!(paths.len(), 10, "component instances: {paths:?}");
    for path in &paths {
        assert!(path.starts_with("root"), "non-root path: {path}");
    }

    let serialized = serialize(&snapshot, &library);
    assert!(
        !serialized.contains("left_2")
            && !serialized.contains("right_2")
            && !serialized.contains("top_2")
            && !serialized.contains("card_2"),
        "repeated identical named components must share their statement: {serialized}"
    );
    let reparsed = parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    assert_unique_component_paths(&reparsed);
    assert_eq!(
        statement_names(&reparsed),
        ["root", "left", "right", "top", "card"],
        "serialized source: {serialized}"
    );
}

fn library_with_colliding_prop_paths() -> crabui::ValidatedLibrary {
    let text = common::load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    value["schema"]["properties"]["Dual"] = serde_json::json!({"$ref": "#/$defs/Dual"});
    value["schema"]["$defs"]["Dual"] = serde_json::json!({
        "type": "object",
        "description": "A synthetic component with prop names that collide with path syntax",
        "properties": {
            "items": {
                "type": "array",
                "items": {"anyOf": [{"$ref": "#/$defs/Text"}]}
            },
            "items[0]": {"$ref": "#/$defs/Text"},
            "items.0": {"$ref": "#/$defs/Text"},
            "items%5B0%5D": {"$ref": "#/$defs/Text"}
        }
    });
    value["components"]["Dual"] = serde_json::json!({
        "signature": "Dual()",
        "description": "A synthetic component with prop names that collide with path syntax"
    });
    crabui::LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

#[test]
fn prop_names_colliding_with_path_syntax_keep_distinct_paths_origins_and_roundtrip() {
    let library = library_with_colliding_prop_paths();
    let source = "root = Dual([array_child], bracket_child, dot_child, percent_child)\narray_child = Text(\"array child\")\nbracket_child = Text(\"bracket child\")\ndot_child = Text(\"dot child\")\npercent_child = Text(\"percent child\")\n";
    let snapshot = parse(source, &library);
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));

    let array_child = match root.prop("items").expect("items prop") {
        Node::Array(items) => as_component(&items[0]),
        other => panic!("expected items array, got {other:?}"),
    };
    let bracket_child = as_component(root.prop("items[0]").expect("items[0] prop"));
    let dot_child = as_component(root.prop("items.0").expect("items.0 prop"));
    let percent_child = as_component(root.prop("items%5B0%5D").expect("escaped prop"));

    assert_eq!(array_child.path().as_str(), "root.items[0]");
    assert_eq!(bracket_child.path().as_str(), "root.items%5B0%5D");
    assert_eq!(dot_child.path().as_str(), "root.items%2E0");
    assert_eq!(percent_child.path().as_str(), "root.items%255B0%255D");

    let paths: std::collections::HashSet<_> = [
        array_child.path(),
        bracket_child.path(),
        dot_child.path(),
        percent_child.path(),
    ]
    .into_iter()
    .collect();
    assert_eq!(paths.len(), 4, "instance paths must stay unique");

    let serialized = serialize(&snapshot, &library);
    assert!(
        serialized.contains("root = Dual([array_child], bracket_child, dot_child, percent_child)"),
        "serialized source: {serialized}"
    );
    for (name, text) in [
        ("array_child", "array child"),
        ("bracket_child", "bracket child"),
        ("dot_child", "dot child"),
        ("percent_child", "percent child"),
    ] {
        assert!(
            serialized.contains(&format!("{name} = Text(\"{text}\")")),
            "missing distinct origin statement for {name}: {serialized}"
        );
    }

    let reparsed = parse(&serialized, &library);
    assert_eq!(
        statement_names(&reparsed),
        [
            "root",
            "array_child",
            "bracket_child",
            "dot_child",
            "percent_child"
        ],
        "serialized source: {serialized}"
    );
    assert_eq!(
        reparsed.evaluated_tree().root(),
        snapshot.evaluated_tree().root(),
        "serialized source: {serialized}"
    );
    let reparsed_root = as_component(reparsed.evaluated_tree().root().expect("root"));
    assert_eq!(
        as_component(reparsed_root.prop("items[0]").expect("items[0] prop")).path(),
        bracket_child.path()
    );
}

fn nested_value_arrays(depth: usize) -> Value {
    let mut value = Value::Null;
    for _ in 0..depth {
        value = Value::Array(vec![value]);
    }
    value
}

fn nested_value_objects(depth: usize) -> Value {
    let mut value = Value::Null;
    for _ in 0..depth {
        let mut object = Object::new();
        object.insert("a", value);
        value = Value::Object(object);
    }
    value
}

fn drop_value_iteratively(value: Value) {
    let mut stack = vec![value];
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(items) => stack.extend(items),
            Value::Object(object) => {
                for (_, child) in object {
                    stack.push(child);
                }
            }
            _ => {}
        }
    }
}

#[test]
fn serialize_tree_handles_deeply_nested_state_values_iteratively() {
    let library = load_validated_library();
    let depth = 10_000;
    let mut state = Object::new();
    state.insert("$deepArray", nested_value_arrays(depth));
    state.insert("$deepObject", nested_value_objects(depth));

    let serialized = serialize_tree(&EvaluatedTree::default(), &state, &library);
    let expected = format!(
        "$deepArray = {}null{}\n$deepObject = {}null{}\n",
        "[".repeat(depth),
        "]".repeat(depth),
        "{a: ".repeat(depth),
        "}".repeat(depth)
    );
    assert_eq!(serialized, expected);
    assert_eq!(
        serialized,
        serialize_tree(&EvaluatedTree::default(), &state, &library)
    );

    for (_, value) in state {
        drop_value_iteratively(value);
    }
}
