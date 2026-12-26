//! Public-API tests for OpenUI 1.0 program analysis and component validation.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::diagnostics::codes;
use crabui::parser::{ComponentInstance, Node, parse};
use crabui::value::Value;

fn as_component(node: &Node) -> &ComponentInstance {
    match node {
        Node::Component(component) => component,
        other => panic!("expected component node, got {other:?}"),
    }
}

#[test]
fn inline_reserved_reports_only_in_value_positions_and_evaluates_to_nothing() {
    let library = load_validated_library();

    let inline_array = parse(
        "root = Stack([Text(\"a\"), Query(\"listTickets\", {}, {})])\n",
        &library,
    );
    let root = as_component(inline_array.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
    let diagnostic = inline_array
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::INLINE_RESERVED)
        .expect("inline-reserved diagnostic");
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Parser);
    assert_eq!(diagnostic.statement_id(), Some("root"));
    assert_eq!(diagnostic.severity(), None);

    let inline_mutation = parse(
        "root = Stack([Text(\"a\"), Mutation(\"create\", {})])\n",
        &library,
    );
    let root = as_component(inline_mutation.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
    assert!(
        inline_mutation
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::INLINE_RESERVED
                && diagnostic.statement_id() == Some("root"))
    );

    let computed = parse(
        "root = Stack([Text(Query(\"listTickets\", {}, {}) == null ? \"null\" : \"other\")])\n",
        &library,
    );
    assert!(
        computed
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::INLINE_RESERVED)
    );
    let root = as_component(computed.evaluated_tree().root().expect("root"));
    let text = as_component(&root.children()[0]);
    assert_eq!(
        text.prop("text"),
        Some(&Node::Value(Value::String("null".to_owned())))
    );

    let whole_statement = parse(
        "data = Query(\"listTickets\", {}, {rows: []})\nroot = Stack([])\n",
        &library,
    );
    assert!(
        whole_statement
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::INLINE_RESERVED)
    );
    assert_eq!(
        whole_statement
            .statements()
            .iter()
            .find(|statement| statement.name() == "data")
            .expect("data statement")
            .kind(),
        crabui::StatementKind::Query
    );
}

#[test]
fn unknown_function_reports_diagnostic_and_keeps_statement() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([t])\nt = Text(@Nope(1) == null ? \"was null\" : \"not null\")\n",
        &library,
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let text = as_component(&root.children()[0]);
    assert_eq!(
        text.prop("text"),
        Some(&Node::Value(Value::String("was null".to_owned())))
    );
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::UNKNOWN_FUNCTION)
        .expect("unknown-function diagnostic");
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Parser);
    assert_eq!(diagnostic.statement_id(), Some("t"));
    assert_eq!(diagnostic.severity(), None);
    assert!(
        diagnostic
            .hint()
            .is_some_and(|hint| hint.contains("Available functions")),
        "unknown-function hint should list available names: {:?}",
        diagnostic.hint()
    );

    let known = parse(
        "root = Stack([Text(@Upper($value) == null ? \"known\" : \"known\")])\n$value = \"x\"\ngo = Action([@Set($value, \"y\"), @Reset($value), @ToAssistant(\"done\"), @OpenUrl(\"https://example.com\")])\n",
        &library,
    );
    assert!(
        known
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::UNKNOWN_FUNCTION),
        "known built-ins, actions, and declared custom functions must not be unknown: {:?}",
        known.diagnostics()
    );
}

fn library_with_extra_components() -> crabui::ValidatedLibrary {
    let text = common::load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    let schema = &mut value["schema"];
    schema["properties"]["Badge"] = serde_json::json!({"$ref": "#/$defs/Badge"});
    schema["properties"]["Legacy"] = serde_json::json!({"$ref": "#/$defs/Legacy"});
    schema["$defs"]["Badge"] = serde_json::json!({
        "type": "object",
        "description": "A badge with a default tone",
        "properties": {
            "label": {"type": "string"},
            "tone": {"type": "string", "enum": ["gray", "red"], "default": "gray"}
        },
        "required": ["label"]
    });
    schema["$defs"]["Legacy"] = serde_json::json!({
        "type": "object",
        "description": "A component with a legacy defaulted prop",
        "properties": {
            "label": {"type": "string"},
            "extra": {"type": "string", "default": "x"}
        },
        "required": ["label", "extra"]
    });
    value["components"]["Badge"] = serde_json::json!({
        "signature": "Badge(label: string, tone?: \"gray\" | \"red\")",
        "description": "A badge with a default tone"
    });
    value["components"]["Legacy"] = serde_json::json!({
        "signature": "Legacy(label: string, extra?: string)",
        "description": "A component with a legacy defaulted prop"
    });
    crabui::LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

#[test]
fn unknown_component_is_dropped_with_available_component_hint() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([Text(\"a\"), chart])\nchart = Chart([1, 2])\n",
        &library,
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::UNKNOWN_COMPONENT)
        .expect("unknown-component diagnostic");
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Parser);
    assert_eq!(diagnostic.statement_id(), Some("chart"));
    assert_eq!(diagnostic.component(), Some("Chart"));
    assert!(
        diagnostic
            .hint()
            .is_some_and(|hint| hint.contains("Available components"))
    );
    assert!(
        diagnostic.hint().expect("hint").contains("Stack"),
        "available components hint should name library components: {:?}",
        diagnostic.hint()
    );
    assert_eq!(snapshot.orphans(), Vec::<String>::new());

    let root_unknown = parse("root = Chart(1)\n", &library);
    assert!(root_unknown.evaluated_tree().root().is_none());
    assert!(
        root_unknown
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::UNKNOWN_COMPONENT
                && diagnostic.statement_id() == Some("root")
                && diagnostic.component() == Some("Chart"))
    );
}

#[test]
fn required_prop_errors_drop_component_with_statement_component_path_and_hint() {
    let library = load_validated_library();

    let missing = parse(
        "root = Stack([Text(\"a\"), chart])\nchart = Metric(\"Revenue\")\n",
        &library,
    );
    let root = as_component(missing.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
    let diagnostic = missing
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::MISSING_REQUIRED)
        .expect("missing-required diagnostic");
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Parser);
    assert_eq!(diagnostic.statement_id(), Some("chart"));
    assert_eq!(diagnostic.component(), Some("Metric"));
    assert_eq!(diagnostic.path(), Some("/value"));
    assert_eq!(
        diagnostic.hint(),
        Some("Signature: Metric(label*, value*). * marks required")
    );
    assert_eq!(diagnostic.severity(), None);

    let null_required = parse(
        "root = Stack([Text(\"a\"), bad])\nbad = Text(null)\n",
        &library,
    );
    let root = as_component(null_required.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
    let diagnostic = null_required
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::NULL_REQUIRED)
        .expect("null-required diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("bad"));
    assert_eq!(diagnostic.component(), Some("Text"));
    assert_eq!(diagnostic.path(), Some("/text"));
    assert_eq!(
        diagnostic.hint(),
        Some("Signature: Text(text*, variant). * marks required")
    );

    let null_required_literal = parse("root = Text(null)\n", &library);
    assert!(null_required_literal.evaluated_tree().root().is_none());
    assert!(
        null_required_literal
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::NULL_REQUIRED)
    );
}

#[test]
fn type_mismatch_removes_optional_props_drops_required_components_and_keeps_rest() {
    let library = load_validated_library();

    let optional = parse(
        "root = Stack([t, card])\nt = Tag(\"x\", \"purple\")\ncard = Card(\"T\", Text(\"a\"))\n",
        &library,
    );
    let root = as_component(optional.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 2);
    let tag = as_component(&root.children()[0]);
    assert_eq!(tag.component(), "Tag");
    assert_eq!(
        tag.prop("text"),
        Some(&Node::Value(Value::String("x".to_owned())))
    );
    assert_eq!(tag.prop("color"), None);
    let card = as_component(&root.children()[1]);
    assert_eq!(card.component(), "Card");
    assert_eq!(card.prop("children"), None);
    let mismatches: Vec<_> = optional
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .collect();
    assert_eq!(mismatches.len(), 2);
    assert!(mismatches.iter().any(|diagnostic| {
        diagnostic.statement_id() == Some("t")
            && diagnostic.component() == Some("Tag")
            && diagnostic.path() == Some("/color")
            && diagnostic.hint() == Some("Signature: Tag(text*, color). * marks required")
    }));
    assert!(mismatches.iter().any(|diagnostic| {
        diagnostic.statement_id() == Some("card")
            && diagnostic.component() == Some("Card")
            && diagnostic.path() == Some("/children")
    }));

    let required = parse(
        "root = Stack([Text(\"keep\"), metric])\nmetric = Metric(\"x\", \"not-a-number\")\n",
        &library,
    );
    let root = as_component(required.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
    let diagnostic = required
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .expect("type-mismatch diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("metric"));
    assert_eq!(diagnostic.component(), Some("Metric"));
    assert_eq!(diagnostic.path(), Some("/value"));
}

#[test]
fn excess_arguments_are_dropped_and_reported_with_component_hint() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([t])\nt = Text(\"a\", \"body\", \"extra\")\n",
        &library,
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let text = as_component(&root.children()[0]);
    assert_eq!(
        text.prop("text"),
        Some(&Node::Value(Value::String("a".to_owned())))
    );
    assert_eq!(
        text.prop("variant"),
        Some(&Node::Value(Value::String("body".to_owned())))
    );
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::EXCESS_ARGS)
        .expect("excess-args diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("t"));
    assert_eq!(diagnostic.component(), Some("Text"));
    assert_eq!(
        diagnostic.hint(),
        Some("Signature: Text(text*, variant). * marks required")
    );
}

#[test]
fn schema_defaults_fill_missing_invalid_and_null_optional_arguments() {
    let library = library_with_extra_components();

    let omitted = parse("root = Stack([b])\nb = Badge(\"new\")\n", &library);
    let root = as_component(omitted.evaluated_tree().root().expect("root"));
    let badge = as_component(&root.children()[0]);
    assert_eq!(
        badge.prop("tone"),
        Some(&Node::Value(Value::String("gray".to_owned())))
    );
    assert!(
        omitted
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::MISSING_REQUIRED
                && diagnostic.code() != codes::NULL_REQUIRED)
    );

    let invalid = parse("root = Stack([b])\nb = Badge(\"new\", 5)\n", &library);
    let root = as_component(invalid.evaluated_tree().root().expect("root"));
    let badge = as_component(&root.children()[0]);
    assert_eq!(
        badge.prop("tone"),
        Some(&Node::Value(Value::String("gray".to_owned())))
    );
    let diagnostic = invalid
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .expect("type-mismatch diagnostic");
    assert_eq!(diagnostic.path(), Some("/tone"));
    assert_eq!(diagnostic.component(), Some("Badge"));

    let null_optional = parse("root = Stack([b])\nb = Badge(\"new\", null)\n", &library);
    let root = as_component(null_optional.evaluated_tree().root().expect("root"));
    let badge = as_component(&root.children()[0]);
    assert_eq!(
        badge.prop("tone"),
        Some(&Node::Value(Value::String("gray".to_owned())))
    );
    assert!(
        null_optional
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::NULL_REQUIRED)
    );

    let legacy = parse("root = Stack([l])\nl = Legacy(\"a\")\n", &library);
    let root = as_component(legacy.evaluated_tree().root().expect("root"));
    let legacy_component = as_component(&root.children()[0]);
    assert_eq!(
        legacy_component.prop("extra"),
        Some(&Node::Value(Value::String("x".to_owned())))
    );
    assert!(
        legacy
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::MISSING_REQUIRED
                && diagnostic.code() != codes::NULL_REQUIRED)
    );

    let dropped = parse("root = Stack([Text(\"keep\"), b])\nb = Badge()\n", &library);
    let root = as_component(dropped.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
    assert!(
        dropped
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::MISSING_REQUIRED
                && diagnostic.path() == Some("/label"))
    );
}
