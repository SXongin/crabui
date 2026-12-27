//! Public-API tests for OpenUI 1.0 expression and value evaluation.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::diagnostics::codes;
use crabui::parser::{ComponentInstance, Node, parse, parse_with};
use crabui::value::{Number, Value};
use crabui::{Limits, ValidatedLibrary};

fn as_component(node: &Node) -> &ComponentInstance {
    match node {
        Node::Component(component) => component,
        other => panic!("expected component node, got {other:?}"),
    }
}

/// Evaluates each expression as an element of a `Col` data array and returns
/// the evaluated element nodes.
fn eval_expressions(expressions: &[&str], library: &ValidatedLibrary) -> Vec<Node> {
    let elements = expressions.join(", ");
    let source = format!("root = Stack([Table([Col(\"v\", [{elements}])])])\n");
    let snapshot = parse(&source, library);
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::PARSE_FAILED),
        "parse failed for {source}: {:?}",
        snapshot.diagnostics()
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let table = as_component(&root.children()[0]);
    let columns = match table.prop("columns").expect("columns prop") {
        Node::Array(columns) => columns,
        other => panic!("expected columns array, got {other:?}"),
    };
    let col = as_component(&columns[0]);
    match col.prop("data").expect("data prop") {
        Node::Array(items) => items.clone(),
        other => panic!("expected data array, got {other:?}"),
    }
}

fn eval_value(expression: &str, library: &ValidatedLibrary) -> Node {
    let mut values = eval_expressions(&[expression], library);
    assert_eq!(
        values.len(),
        1,
        "expression {expression} should yield one value"
    );
    values.remove(0)
}

fn number(value: f64) -> Node {
    Node::Value(Value::Number(Number::new(value).expect("finite")))
}

#[test]
fn operator_precedence_associativity_and_grouping_match_openui() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "1 + 2 * 3 - 4 / 2",
            "-2 * -3",
            "7 % 4",
            "10 - 2 - 3",
            "2 > 1 == true",
            "!!\"x\" && \"ok\"",
            "1 || 2 && 0",
            "(1 + 2) * 3",
            "1 - (2 - 3)",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            number(5.0),
            number(6.0),
            number(3.0),
            number(5.0),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::String("ok".to_owned())),
            number(1.0),
            number(9.0),
            number(2.0),
        ]
    );
}

#[test]
fn minus_after_brace_and_value_boundaries_follow_language_number_rules() {
    // language.md §1.3: "A `-` starts a number only when a digit follows and
    // the previous token is not a value (a literal, reference, call, `)`, or
    // `]`, but not `}`)." So `}` does not make `-2` subtraction, while `]`
    // and `)` do.
    let library = load_validated_library();

    assert_eq!(
        eval_value("@Count([{a: 1}-2])", &library),
        number(2.0),
        "a closing brace is not a value, so -2 is a second negative number"
    );
    assert_eq!(eval_value("@Last([{a: 1}-2])", &library), number(-2.0));
    assert_eq!(eval_value("@Count([{a:1}-5])", &library), number(2.0));
    assert_eq!(eval_value("@Last([{a:1}-5])", &library), number(-5.0));
    assert_eq!(
        eval_value("@Count([{a: 1} - 2])", &library),
        number(1.0),
        "a spaced minus is subtraction, yielding one array element"
    );

    let source = "root = Stack([Text(\"count=\" + @Count([{a: 1}-2]))])\n";
    let snapshot = parse(source, &library);
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let text = as_component(&root.children()[0]);
    assert_eq!(
        text.prop("text"),
        Some(&Node::Value(Value::String("count=2".to_owned())))
    );

    assert_eq!(
        eval_value("@Count([1 -2])", &library),
        number(1.0),
        "minus after a value is subtraction"
    );
    assert_eq!(eval_value("@Count([1, -2])", &library), number(2.0));
    assert_eq!(eval_value("@Last([1, -2])", &library), number(-2.0));

    let values = eval_expressions(&["[1, 2]-2", "(1)-2"], &library);
    assert_eq!(values, vec![number(-2.0), number(-1.0)]);

    let unary = eval_expressions(&["-{a: 1}", "-[1, 2]"], &library);
    assert_eq!(unary, vec![number(0.0), number(0.0)]);
}

#[test]
fn ecma_coercion_loose_equality_and_arithmetic_semantics_match_openui() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "\"5\" * 2",
            "\"abc\" * 2",
            "true + 1",
            "null + 1",
            "\"a\" + null",
            "5 == \"5\"",
            "\"\" == 0",
            "null == 0",
            "7 / 0",
            "7 % 0",
            "\"a\" + 1",
            "1 + 2 + \"x\"",
            "null || \"fallback\"",
            "0 && \"no\"",
            "!0",
            "-\"3\"",
            "3 >= \"3\"",
            "true == 1",
            "false == 0",
            "null == null",
            "\"abc\" == 0",
            "\" \" == 0",
            "![]",
            "!{}",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            number(10.0),
            number(0.0),
            number(2.0),
            number(1.0),
            Node::Value(Value::String("a".to_owned())),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(false)),
            number(0.0),
            number(0.0),
            Node::Value(Value::String("a1".to_owned())),
            Node::Value(Value::String("3x".to_owned())),
            Node::Value(Value::String("fallback".to_owned())),
            number(0.0),
            Node::Value(Value::Bool(true)),
            number(-3.0),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(false)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(false)),
            Node::Value(Value::Bool(false)),
        ]
    );
}

fn bool_node(value: bool) -> Node {
    Node::Value(Value::Bool(value))
}

#[test]
fn distinct_object_like_values_compare_unequal_under_loose_equality() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "{a: 1} == {a: 1}",
            "{a: 1} == {a: 2}",
            "[1, 2] == [1, 2]",
            "[1, 2] == [2, 1]",
            "{a: [1, {b: 2}]} == {a: [1, {b: 2}]}",
            "{a: 1} != {a: 2}",
            "{a: 1} != {a: 1}",
            "[] == []",
            "{} == {}",
            "[] != []",
            "Text(\"a\") == Text(\"a\")",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            bool_node(false),
            bool_node(false),
            bool_node(false),
            bool_node(false),
            bool_node(false),
            bool_node(true),
            bool_node(true),
            bool_node(false),
            bool_node(false),
            bool_node(true),
            bool_node(false),
        ]
    );
}

#[test]
fn referenced_objects_arrays_and_components_compare_equal_to_themselves() {
    let library = load_validated_library();
    let source = "obj = {a: 1}\nalias = obj\narr = [1, 2]\nwidget = Text(\"hi\")\nother = Text(\"hi\")\nroot = Stack([Table([Col(\"eq\", [obj == obj, obj != obj, arr == arr, arr != arr, widget == widget, widget != widget, (obj) == obj, obj == (obj), alias == obj, alias != obj, widget == other, widget != other])])])\n";
    let snapshot = parse(source, &library);
    let columns = table_columns(&snapshot);
    assert_eq!(
        col_data(&columns[0]),
        vec![
            bool_node(true),
            bool_node(false),
            bool_node(true),
            bool_node(false),
            bool_node(true),
            bool_node(false),
            bool_node(true),
            bool_node(true),
            bool_node(true),
            bool_node(false),
            bool_node(false),
            bool_node(true),
        ]
    );
}

#[test]
fn repeated_member_and_index_reads_compare_by_referent() {
    let library = load_validated_library();
    let source = r#"$key = "child"
obj = {child: {x: 1}, other: {x: 1}}
child_alias = obj.child
key = "child"
items = [{x: 1}, {x: 2}]
compound = {child: Text("hi"), other: Text("hi")}
root = Stack([Table([Col("eq", [
  obj.child == obj.child,
  obj.child != obj.child,
  obj.child.x == obj.child.x,
  obj.child.x != obj.child.x,
  obj.child == obj.other,
  obj.child == child_alias,
  child_alias == obj.child,
  obj["child"] == obj.child,
  obj.child == obj["child"],
  obj.child == obj.child.x,
  (obj.child) == obj.child,
  items[0] == items[0],
  items[0] != items[0],
  items[0] == items[1],
  items[0].x == items[0].x,
  obj[key] == obj[key],
  obj[key] != obj[key],
  obj[$key] == obj[$key],
  obj[$key] != obj[$key],
  compound.child == compound.child,
  compound.child != compound.child,
  compound.child == compound.other
])])])
"#;
    let snapshot = parse(source, &library);
    let columns = table_columns(&snapshot);
    assert_eq!(
        col_data(&columns[0]),
        vec![
            bool_node(true),
            bool_node(false),
            bool_node(true),
            bool_node(false),
            bool_node(false),
            bool_node(true),
            bool_node(true),
            bool_node(true),
            bool_node(true),
            bool_node(false),
            bool_node(true),
            bool_node(true),
            bool_node(false),
            bool_node(false),
            bool_node(true),
            bool_node(true),
            bool_node(false),
            bool_node(true),
            bool_node(false),
            bool_node(true),
            bool_node(false),
            bool_node(false),
        ]
    );

    let values = eval_expressions(
        &[
            "({a: {b: 1}}).a == ({a: {b: 1}}).a",
            "({a: {b: 1}}).a != ({a: {b: 1}}).a",
        ],
        &library,
    );
    assert_eq!(values, vec![bool_node(false), bool_node(true)]);
}

#[test]
fn state_and_loop_bindings_compare_equal_to_themselves() {
    let library = load_validated_library();
    let source = r#"$o = {a: 1}
items = [{a: 1}, {a: 2}]
root = Stack([Table([state_col, same_col, diff_col])])
state_col = Col("state", [$o == $o, $o != $o, $o == {a: 1}])
same_col = Col("same", @Each(items, "t", t == t))
diff_col = Col("diff", @Each(items, "t", t != t))
"#;
    let snapshot = parse(source, &library);
    let columns = table_columns(&snapshot);
    assert_eq!(
        col_data(&columns[0]),
        vec![bool_node(true), bool_node(false), bool_node(false)]
    );
    assert_eq!(
        col_data(&columns[1]),
        vec![bool_node(true), bool_node(true)]
    );
    assert_eq!(
        col_data(&columns[2]),
        vec![bool_node(false), bool_node(false)]
    );
}

#[test]
fn ecma_number_trimming_excludes_u0085_but_accepts_ecmascript_whitespace() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "\"\u{0085}1\u{0085}\" * 1",
            "\"\u{0085}1\u{0085}\" == 0",
            "\"\u{0085}\" == 0",
            "\"\u{FEFF}2\u{FEFF}\" * 1",
            "\"\u{00A0}3\u{00A0}\" * 1",
            "\"\u{2028}4\u{2029}\" * 1",
            "\"\u{FEFF}\" == 0",
            "\"\u{00A0}\" == 0",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            number(0.0),
            Node::Value(Value::Bool(false)),
            Node::Value(Value::Bool(false)),
            number(2.0),
            number(3.0),
            number(4.0),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
        ]
    );
}

#[test]
fn arithmetic_collapses_non_finite_results_to_null() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "1e308 * 10",
            "1e308 + 1e308",
            "-\"Infinity\"",
            "1e308 * 10 == null",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            Node::Value(Value::Null),
            Node::Value(Value::Null),
            Node::Value(Value::Null),
            Node::Value(Value::Bool(true)),
        ]
    );
}

#[test]
fn number_to_string_follows_ecma_262_formatting() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "0.1 + \"\"",
            "(0.1 + 0.2) + \"\"",
            "1e21 + \"\"",
            "1e20 + \"\"",
            "1e-7 + \"\"",
            "1e-6 + \"\"",
            "-0 + \"\"",
            "\"x\" + true",
            "\"x\" + 2.5",
        ],
        &library,
    );
    let expected_strings = [
        "0.1",
        "0.30000000000000004",
        "1e+21",
        "100000000000000000000",
        "1e-7",
        "0.000001",
        "0",
        "xtrue",
        "x2.5",
    ];
    assert_eq!(
        values,
        expected_strings
            .iter()
            .map(|text| Node::Value(Value::String((*text).to_owned())))
            .collect::<Vec<_>>()
    );
}

#[test]
fn ternary_chooses_branch_by_truthiness_and_is_right_associative() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "true ? \"yes\" : \"no\"",
            "false ? 1 : true ? 2 : 3",
            "\"\" ? 1 : 2",
            "[] ? 3 : 4",
            "null ? 5 : 6",
            "0 ? 7 : 8",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            Node::Value(Value::String("yes".to_owned())),
            number(2.0),
            number(2.0),
            number(3.0),
            number(6.0),
            number(8.0),
        ]
    );
}

fn table_columns(snapshot: &crabui::parser::ProgramSnapshot) -> Vec<Node> {
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let table = as_component(&root.children()[0]);
    match table.prop("columns").expect("columns prop") {
        Node::Array(columns) => columns.clone(),
        other => panic!("expected columns array, got {other:?}"),
    }
}

fn col_data(column: &Node) -> Vec<Node> {
    match as_component(column).prop("data") {
        Some(Node::Array(items)) => items.clone(),
        None => Vec::new(),
        Some(other) => panic!("expected data array, got {other:?}"),
    }
}

#[test]
fn member_access_plucks_arrays_indexes_objects_and_propagates_null() {
    let library = load_validated_library();
    let source = r#"root = Stack([Table([names, ns, misc, digits])])
rows = [{name: "a", n: 1}, {name: "b"}]
o = {k: "v", 0: "zero", "0.1": "dotted"}
nothing = null
names = Col("names", rows.name)
ns = Col("ns", rows.n)
misc = Col("misc", [rows.length, rows[1].name, o["k"], nothing.field, o[nothing]])
m = [[1, 2], [3, 4]]
digits = Col("d", [m[1][0], o.0, m.0, o.0.1, o.length, [], [1, 2].length])
"#;
    let snapshot = parse(source, &library);
    let columns = table_columns(&snapshot);
    assert_eq!(columns.len(), 4);
    assert_eq!(
        col_data(&columns[0]),
        vec![
            Node::Value(Value::String("a".to_owned())),
            Node::Value(Value::String("b".to_owned())),
        ]
    );
    assert_eq!(
        col_data(&columns[1]),
        vec![number(1.0), Node::Value(Value::Null)]
    );
    assert_eq!(
        col_data(&columns[2]),
        vec![
            number(2.0),
            Node::Value(Value::String("b".to_owned())),
            Node::Value(Value::String("v".to_owned())),
            Node::Value(Value::Null),
            Node::Value(Value::Null),
        ]
    );
    let digit_nodes = col_data(&columns[3]);
    assert_eq!(
        digit_nodes,
        vec![
            number(3.0),
            Node::Value(Value::String("zero".to_owned())),
            Node::Array(vec![number(1.0), number(3.0)]),
            Node::Value(Value::String("dotted".to_owned())),
            Node::Value(Value::Null),
            Node::Array(Vec::new()),
            number(2.0),
        ]
    );
}

#[test]
fn member_and_index_edge_cases_return_null_without_panics() {
    let library = load_validated_library();
    let source = r#"root = Stack([Table([c])])
arr = [10, 20]
o = {k: "v", 0: "zero"}
nothing = null
c = Col("c", [
  arr[1],
  arr[1.5],
  arr[-1],
  arr["0"],
  arr["abc"],
  arr[5],
  o["missing"],
  o[0],
  o.k,
  nothing,
  nothing.k,
  arr.other,
  "text".length
])
"#;
    let snapshot = parse(source, &library);
    let columns = table_columns(&snapshot);
    let data = col_data(&columns[0]);
    assert_eq!(
        data,
        vec![
            number(20.0),
            Node::Value(Value::Null),
            Node::Value(Value::Null),
            number(10.0),
            number(10.0),
            Node::Value(Value::Null),
            Node::Value(Value::Null),
            Node::Value(Value::String("zero".to_owned())),
            Node::Value(Value::String("v".to_owned())),
            Node::Value(Value::Null),
            Node::Value(Value::Null),
            Node::Array(vec![Node::Value(Value::Null), Node::Value(Value::Null),]),
            Node::Value(Value::Null),
        ]
    );
}

fn string_node(text: &str) -> Node {
    Node::Value(Value::String(text.to_owned()))
}

#[test]
fn builtin_aggregates_and_numeric_helpers_follow_spec() {
    let library = load_validated_library();
    let values = eval_expressions(
        &[
            "@Count([1, 2, 3])",
            "@Count([])",
            "@Count(\"x\")",
            "@First([1, 2])",
            "@Last([1, 2])",
            "@First([])",
            "@Last([])",
            "@First(\"x\")",
            "@Sum([1, \"2\", true, null, \"abc\"])",
            "@Sum([])",
            "@Sum(\"x\")",
            "@Avg([2, 4, \"6\"])",
            "@Avg([])",
            "@Min([3, 1, -2, \"4\"])",
            "@Max([3, 1, -2, \"4\"])",
            "@Min([])",
            "@Max([])",
            "@Round(2.5)",
            "@Round(-2.5)",
            "@Round(1.2345, 2)",
            "@Round(1.235, 2)",
            "@Abs(-3)",
            "@Abs(\"-2.5\")",
            "@Abs(null)",
            "@Floor(2.9)",
            "@Floor(-2.1)",
            "@Ceil(2.1)",
            "@Ceil(-2.9)",
            "@Round([1.25, 1.5], 1)",
            "@Abs([-1, 2, [-3]])",
            "@Floor([1.9, -1.1])",
            "@Ceil([1.1, -1.9])",
        ],
        &library,
    );
    assert_eq!(
        values,
        vec![
            number(3.0),
            number(0.0),
            number(0.0),
            number(1.0),
            number(2.0),
            Node::Value(Value::Null),
            Node::Value(Value::Null),
            Node::Value(Value::Null),
            number(4.0),
            number(0.0),
            number(0.0),
            number(4.0),
            number(0.0),
            number(-2.0),
            number(4.0),
            number(0.0),
            number(0.0),
            number(3.0),
            number(-2.0),
            number(1.23),
            number(1.24),
            number(3.0),
            number(2.5),
            number(0.0),
            number(2.0),
            number(-3.0),
            number(3.0),
            number(-2.0),
            Node::Array(vec![number(1.3), number(1.5)]),
            Node::Array(vec![
                number(1.0),
                number(2.0),
                Node::Array(vec![number(3.0)]),
            ]),
            Node::Array(vec![number(1.0), number(-2.0)]),
            Node::Array(vec![number(2.0), number(-1.0)]),
        ]
    );
}

#[test]
fn builtin_filter_supports_ops_field_paths_and_non_arrays() {
    let library = load_validated_library();
    let source = r#"root = Stack([Table([c])])
rows = [
  {name: "a", status: "open", customer: {name: "Ada", age: 30}},
  {name: "b", status: "closed", customer: {name: "Bob", age: 20}},
  {name: "c", status: "open", customer: {name: "Cara", age: 40}},
  {name: "d"}
]
c = Col("c", [
  @Filter(rows, "status", "==", "open").name,
  @Filter(rows, "status", "!=", "open").name,
  @Filter(rows, "customer.age", ">", 25).name,
  @Filter(rows, "customer.name", "contains", "a").customer.name,
  @Filter(rows, "status", null, "open").name,
  @Filter(rows, "status", "bogus", "open").name,
  @Filter(rows, "status", "open").name,
  @Filter("x", "status", "==", "open"),
  @Filter(["a", "b", "ab"], "", "==", "b"),
  @Filter(["a", "b", "ab"], "", "contains", "b"),
  @Filter([1, 2, 3], "", "<=", 2)
])
"#;
    let snapshot = parse(source, &library);
    let columns = table_columns(&snapshot);
    let data = col_data(&columns[0]);
    assert_eq!(
        data,
        vec![
            Node::Array(vec![string_node("a"), string_node("c")]),
            Node::Array(vec![string_node("b"), string_node("d")]),
            Node::Array(vec![string_node("a"), string_node("c")]),
            Node::Array(vec![string_node("Ada"), string_node("Cara")]),
            Node::Array(vec![string_node("a"), string_node("c")]),
            Node::Array(Vec::new()),
            Node::Array(Vec::new()),
            Node::Array(Vec::new()),
            Node::Array(vec![string_node("b")]),
            Node::Array(vec![string_node("b"), string_node("ab")]),
            Node::Array(vec![number(1.0), number(2.0)]),
        ]
    );
}

#[test]
fn builtin_sort_uses_pinned_collation_numeric_strings_and_dot_paths() {
    let library = load_validated_library();
    let source = r#"root = Stack([Table([c])])
rows = [
  {id: "a", n: 1, customer: {rank: "B"}},
  {id: "b", n: 3, customer: {rank: "a"}},
  {id: "c", n: 2, customer: {rank: "B"}}
]
stable = [{id: "x", k: 1}, {id: "y", k: 1}, {id: "z", k: 2}]
c = Col("c", [
  @Sort(["b", "B", "a", "é", "Z"], ""),
  @Sort(["10", "9", "100"], ""),
  @Sort(rows, "n").id,
  @Sort(rows, "n", "desc").id,
  @Sort(rows, "customer.rank").id,
  @Sort(rows, "customer.rank", "desc").id,
  @Sort("x", ""),
  @Sort([{k: "b"}, {k: null}, {k: "a"}], "k").k,
  @Sort([3, "10", 2, 1], ""),
  @Sort([1, 2, 3], "", "asc"),
  @Sort([1, 2, 3], "", "DESC"),
  @Sort(stable, "k", "desc").id,
  @Sort([], ""),
  @Sort([{id: "p", k: 1}, {id: "q", k: 1}], "k", "desc").id
])
"#;
    let snapshot = parse(source, &library);
    let columns = table_columns(&snapshot);
    let data = col_data(&columns[0]);
    assert_eq!(
        data,
        vec![
            Node::Array(vec![
                string_node("a"),
                string_node("b"),
                string_node("B"),
                string_node("é"),
                string_node("Z"),
            ]),
            Node::Array(vec![
                string_node("9"),
                string_node("10"),
                string_node("100")
            ]),
            Node::Array(vec![string_node("a"), string_node("c"), string_node("b")]),
            Node::Array(vec![string_node("b"), string_node("c"), string_node("a")]),
            Node::Array(vec![string_node("b"), string_node("a"), string_node("c")]),
            Node::Array(vec![string_node("a"), string_node("c"), string_node("b")]),
            string_node("x"),
            Node::Array(vec![
                Node::Value(Value::Null),
                string_node("a"),
                string_node("b"),
            ]),
            Node::Array(vec![
                number(1.0),
                number(2.0),
                number(3.0),
                string_node("10"),
            ]),
            Node::Array(vec![number(1.0), number(2.0), number(3.0)]),
            Node::Array(vec![number(1.0), number(2.0), number(3.0)]),
            Node::Array(vec![string_node("z"), string_node("x"), string_node("y")]),
            Node::Array(Vec::new()),
            Node::Array(vec![string_node("p"), string_node("q")]),
        ]
    );
}

#[test]
fn sort_handles_cyclic_mixed_comparator_deterministically_without_panicking() {
    let library = load_validated_library();
    let source = r#"root = Stack([Table([c])])
c = Col("v", [
  @Sort([2, "10", "1x"], ""),
  @Sort([2, "1x", "10"], ""),
  @Sort([2, "10", "1x"], "", "desc"),
  @Sort([2, "10", "1x", "b", null, true], "")
])
"#;
    let snapshot = parse_with(source, &library, &Limits::default());
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::PARSE_EXCEPTION)
    );
    assert!(snapshot.evaluated_tree().root().is_some());
    let columns = table_columns(&snapshot);
    let data = col_data(&columns[0]);
    assert_eq!(
        data,
        vec![
            Node::Array(vec![number(2.0), string_node("10"), string_node("1x")]),
            Node::Array(vec![number(2.0), string_node("10"), string_node("1x")]),
            Node::Array(vec![number(2.0), string_node("1x"), string_node("10")]),
            Node::Array(vec![
                Node::Value(Value::Null),
                number(2.0),
                string_node("10"),
                string_node("1x"),
                string_node("b"),
                Node::Value(Value::Bool(true)),
            ]),
        ]
    );
    assert_eq!(snapshot, parse_with(source, &library, &Limits::default()));

    let limit_source =
        "root = Stack([Table([c])])\nc = Col(\"v\", [@Sort([2, \"10\", \"1x\"], \"\")])\n";
    let mut saw_limit = false;
    for steps in [1usize, 2, 3, 4, 5, 6, 8, 12] {
        let limited = parse_with(
            limit_source,
            &library,
            &Limits::default().with_max_eval_steps(steps),
        );
        assert!(
            limited
                .diagnostics()
                .iter()
                .all(|diagnostic| diagnostic.code() != codes::PARSE_EXCEPTION)
        );
        if limited
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        {
            saw_limit = true;
            assert!(limited.evaluated_tree().root().is_none());
        }
    }
    assert!(saw_limit, "small step limits must trigger limit-exceeded");
}

#[test]
fn each_evaluates_templates_with_scoped_and_shadowable_variables() {
    let library = load_validated_library();
    let source = r#"root = Stack([Table([c, bare, shadow, nested, non, after])])
t = "statement"
items = [{name: "a", n: 1}, {name: "b", n: 2}]
empty = []
c = Col("c", @Each(items, "t", t.name + ":" + t.n))
bare = Col("bare", @Each(items, t, t.name))
shadow = Col("shadow", [t, @Each([1], "t", t)])
nested = Col("nested", @Each(items, "t", [t.name, @Each([1, 2], "t", t), t.name]))
non = Col("non", [@Each("x", "t", t), @Each(null, "t", t), @Each(empty, "t", t), @Each([1, 2, 3], "x", x * 2)])
after = Col("after", [t])
"#;
    let snapshot = parse(source, &library);
    let columns = table_columns(&snapshot);
    assert_eq!(
        col_data(&columns[0]),
        vec![string_node("a:1"), string_node("b:2")]
    );
    assert_eq!(
        col_data(&columns[1]),
        vec![string_node("a"), string_node("b")]
    );
    assert_eq!(
        col_data(&columns[2]),
        vec![string_node("statement"), Node::Array(vec![number(1.0)]),]
    );
    assert_eq!(
        col_data(&columns[3]),
        vec![
            Node::Array(vec![
                string_node("a"),
                Node::Array(vec![number(1.0), number(2.0)]),
                string_node("a"),
            ]),
            Node::Array(vec![
                string_node("b"),
                Node::Array(vec![number(1.0), number(2.0)]),
                string_node("b"),
            ]),
        ]
    );
    assert_eq!(
        col_data(&columns[4]),
        vec![
            Node::Array(Vec::new()),
            Node::Array(Vec::new()),
            Node::Array(Vec::new()),
            Node::Array(vec![number(2.0), number(4.0), number(6.0)]),
        ]
    );
    assert_eq!(col_data(&columns[5]), vec![string_node("statement")]);
}

#[test]
fn evaluation_step_limit_aborts_atomically_with_limit_exceeded() {
    let library = load_validated_library();
    let source = "$s = 1 + 2\nroot = Stack([Text(\"ok\")])\n";

    let limited = parse_with(source, &library, &Limits::default().with_max_eval_steps(1));
    assert!(limited.evaluated_tree().root().is_none());
    assert!(limited.state_defaults().is_empty());
    assert_eq!(limited.statements().len(), 2);
    assert_eq!(limited.diagnostics().len(), 1);
    let diagnostic = &limited.diagnostics()[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Parser);
    assert_eq!(diagnostic.code(), codes::LIMIT_EXCEEDED);
    assert_eq!(diagnostic.severity(), None);
    assert!(
        diagnostic.message().contains("limit of 1"),
        "step limit message must name the limit: {}",
        diagnostic.message()
    );

    let allowed = parse_with(source, &library, &Limits::default().with_max_eval_steps(64));
    assert!(allowed.evaluated_tree().root().is_some());
    assert!(
        allowed
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::LIMIT_EXCEEDED)
    );
    assert_eq!(
        allowed.state_defaults().get("$s"),
        Some(&Value::Number(Number::new(3.0).expect("finite")))
    );
}

#[test]
fn zero_evaluation_step_limit_disables_the_limit() {
    let library = load_validated_library();
    let source =
        "root = Stack([Table([Col(\"v\", @Each([1, 2, 3, 4, 5], \"x\", @Sum([x, x, x]) + x))])])\n";
    let unlimited = parse_with(source, &library, &Limits::default().with_max_eval_steps(0));
    assert!(unlimited.evaluated_tree().root().is_some());
    assert!(
        unlimited
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::LIMIT_EXCEEDED)
    );

    let limited = parse_with(source, &library, &Limits::default().with_max_eval_steps(12));
    assert!(limited.evaluated_tree().root().is_none());
    assert!(
        limited
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
    );
}

#[test]
fn evaluation_step_limit_bounds_builtin_iteration_and_sorting() {
    let library = load_validated_library();
    let source = "root = Stack([Table([Col(\"v\", [@Count(@Filter([1, 2, 3, 4, 5], \"\", \">\", 0)), @Sort([5, 4, 3, 2, 1], \"\")])])])\n";
    let mut saw_limit = false;
    for steps in [1usize, 2, 5, 8, 12, 20] {
        let snapshot = parse_with(
            source,
            &library,
            &Limits::default().with_max_eval_steps(steps),
        );
        if snapshot
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::LIMIT_EXCEEDED)
        {
            saw_limit = true;
            assert!(
                snapshot.evaluated_tree().root().is_none(),
                "limit exceeded at {steps} steps must abort atomically"
            );
        }
    }
    assert!(
        saw_limit,
        "the small step limits must trigger limit-exceeded"
    );
    let unlimited = parse_with(source, &library, &Limits::default().with_max_eval_steps(0));
    assert!(unlimited.evaluated_tree().root().is_some());
}

#[test]
fn tricky_expressions_never_panic_on_evaluation() {
    let library = load_validated_library();
    let expressions = [
        "@Round(1, 1e300)",
        "@Round(-2.5, -1)",
        "@Sort([], \"\")",
        "@Sort([null, \"10\", 2, \"b\"], \"\")",
        "@Each([1, 2], \"\", null)",
        "@Filter([], \"\", \"\", null)",
        "@Count({a: 1})",
        "[].length",
        "-(1e308 * 10)",
        "let = 1",
    ];
    for expression in expressions {
        let source = format!("root = Stack([Table([Col(\"v\", [{expression}])])])\n");
        let snapshot = parse_with(&source, &library, &Limits::default());
        let repeat = parse_with(&source, &library, &Limits::default());
        assert_eq!(
            snapshot, repeat,
            "expression {expression} must be deterministic"
        );
    }
}

#[test]
fn nested_state_coercion_matches_fixture_program() {
    let library = load_validated_library();
    let source = "root = Stack([Table([c, o])])\nc = Col(\"coerce\", [\"5\" * 2, \"abc\" * 2, true + 1, null + 1, \"a\" + null, 5 == \"5\", \"\" == 0, null == 0])\no = Col(\"op\", [7 / 0, 7 % 0, \"a\" + 1, 1 + 2 + \"x\", $u || \"fallback\", 0 && \"no\", !0, -\"3\", 3 >= \"3\"])\n";
    let snapshot = parse(source, &library);
    assert!(snapshot.evaluated_tree().root().is_some());
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let table = as_component(&root.children()[0]);
    let columns = match table.prop("columns").expect("columns prop") {
        Node::Array(columns) => columns,
        other => panic!("expected columns array, got {other:?}"),
    };
    let first = as_component(&columns[0]);
    let second = as_component(&columns[1]);
    assert_eq!(
        first.prop("data"),
        Some(&Node::Array(vec![
            number(10.0),
            number(0.0),
            number(2.0),
            number(1.0),
            Node::Value(Value::String("a".to_owned())),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(true)),
            Node::Value(Value::Bool(false)),
        ]))
    );
    assert_eq!(
        second.prop("data"),
        Some(&Node::Array(vec![
            number(0.0),
            number(0.0),
            Node::Value(Value::String("a1".to_owned())),
            Node::Value(Value::String("3x".to_owned())),
            Node::Value(Value::String("fallback".to_owned())),
            number(0.0),
            Node::Value(Value::Bool(true)),
            number(-3.0),
            Node::Value(Value::Bool(true)),
        ]))
    );
    assert_eq!(snapshot.state_defaults().get("$u"), Some(&Value::Null));
}

#[test]
fn evaluation_program_with_limits_parses_deterministically() {
    let library = load_validated_library();
    let snapshot = parse_with(
        "root = Stack([Col(\"v\", [1 + 2 * 3])])\n",
        &library,
        &Limits::default(),
    );
    let repeat = parse_with(
        "root = Stack([Col(\"v\", [1 + 2 * 3])])\n",
        &library,
        &Limits::default(),
    );
    assert_eq!(snapshot.evaluated_tree(), repeat.evaluated_tree());
    assert!(eval_value("2 + 2", &library) == number(4.0));
}
