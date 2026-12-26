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
    value["schema"]["properties"]["Badge"] = serde_json::json!({"$ref": "#/$defs/Badge"});
    value["schema"]["properties"]["Legacy"] = serde_json::json!({"$ref": "#/$defs/Legacy"});
    value["schema"]["$defs"]["Badge"] = serde_json::json!({
        "type": "object",
        "description": "A badge with a default tone",
        "properties": {
            "label": {"type": "string"},
            "tone": {"type": "string", "enum": ["gray", "red"], "default": "gray"}
        },
        "required": ["label"]
    });
    value["schema"]["$defs"]["Legacy"] = serde_json::json!({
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
    value["schema"]["properties"]["Panel"] = serde_json::json!({"$ref": "#/$defs/Panel"});
    value["schema"]["$defs"]["Panel"] = serde_json::json!({
        "type": "object",
        "description": "A panel with a single component slot",
        "properties": {
            "content": {"$ref": "#/$defs/Text"}
        }
    });
    value["components"]["Panel"] = serde_json::json!({
        "signature": "Panel(content?: Text)",
        "description": "A panel with a single component slot"
    });
    for parent in ["Stack", "Card", "Form"] {
        let options = value["schema"]["$defs"][parent]["properties"]["children"]["items"]["anyOf"]
            .as_array_mut()
            .expect("component slot anyOf");
        for name in ["Badge", "Legacy", "Panel"] {
            options.push(serde_json::json!({"$ref": format!("#/$defs/{name}")}));
        }
    }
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

#[test]
fn component_slots_filter_data_and_invalid_elements_while_keeping_nulls() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([Text(\"a\"), \"plain\", {title: \"x\"}, card, null])\ncard = Card(\"T\", [Text(\"b\"), 5, null])\n",
        &library,
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let children = root.children();
    assert_eq!(children.len(), 3);
    assert!(matches!(children[0], Node::Component(_)));
    assert!(matches!(children[1], Node::Component(_)));
    assert_eq!(children[2], Node::Value(Value::Null));
    let card = as_component(&children[1]);
    assert_eq!(card.component(), "Card");
    assert_eq!(card.children().len(), 2);
    assert!(matches!(&card.children()[0], Node::Component(child) if child.component() == "Text"));
    assert_eq!(card.children()[1], Node::Value(Value::Null));
    let mismatches: Vec<_> = snapshot
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .collect();
    assert_eq!(mismatches.len(), 3);
    assert_eq!(
        mismatches
            .iter()
            .filter(|diagnostic| diagnostic.statement_id() == Some("root"))
            .count(),
        2
    );
    assert_eq!(
        mismatches
            .iter()
            .filter(|diagnostic| diagnostic.statement_id() == Some("card")
                && diagnostic.component() == Some("Card")
                && diagnostic.path() == Some("/children/1"))
            .count(),
        1
    );
    assert!(
        mismatches
            .iter()
            .filter(|diagnostic| diagnostic.statement_id() == Some("root"))
            .all(|diagnostic| diagnostic.component() == Some("Stack"))
    );
}

#[test]
fn restricted_component_slots_reject_wrong_component_types() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([s])\ns = Select(\"x\", [SelectItem(\"a\", \"A\"), Text(\"bad\"), 5, null])\n",
        &library,
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let select = as_component(&root.children()[0]);
    let items = match select.prop("items").expect("items prop") {
        Node::Array(items) => items.clone(),
        other => panic!("expected items array, got {other:?}"),
    };
    assert_eq!(items.len(), 2);
    assert!(
        matches!(&items[0], Node::Component(component) if component.component() == "SelectItem")
    );
    assert_eq!(items[1], Node::Value(Value::Null));
    let mismatches: Vec<_> = snapshot
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .collect();
    assert_eq!(mismatches.len(), 2);
    assert!(
        mismatches
            .iter()
            .all(|diagnostic| diagnostic.statement_id() == Some("s")
                && diagnostic.component() == Some("Select"))
    );
    let paths: Vec<_> = mismatches
        .iter()
        .filter_map(|diagnostic| diagnostic.path())
        .collect();
    assert_eq!(paths, ["/items/1", "/items/2"]);
}

#[test]
fn direct_component_slot_rejects_data_and_accepts_only_matching_component() {
    let library = library_with_extra_components();

    let data = parse("root = Stack([p])\np = Panel(\"plain\")\n", &library);
    let root = as_component(data.evaluated_tree().root().expect("root"));
    let panel = as_component(&root.children()[0]);
    assert_eq!(panel.component(), "Panel");
    assert_eq!(panel.prop("content"), None);
    let diagnostic = data
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .expect("type-mismatch diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("p"));
    assert_eq!(diagnostic.component(), Some("Panel"));
    assert_eq!(diagnostic.path(), Some("/content"));

    let wrong_component = parse("root = Stack([p])\np = Panel(Card(\"T\"))\n", &library);
    let root = as_component(wrong_component.evaluated_tree().root().expect("root"));
    let panel = as_component(&root.children()[0]);
    assert_eq!(panel.prop("content"), None);
    assert!(
        wrong_component
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH
                && diagnostic.component() == Some("Panel"))
    );

    let valid = parse("root = Stack([p])\np = Panel(Text(\"ok\"))\n", &library);
    let root = as_component(valid.evaluated_tree().root().expect("root"));
    let panel = as_component(&root.children()[0]);
    assert!(
        matches!(panel.prop("content"), Some(Node::Component(child)) if child.component() == "Text")
    );
    assert!(
        valid
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::TYPE_MISMATCH)
    );
}

#[test]
fn unresolved_and_invalid_array_elements_are_omitted_while_null_literals_survive() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([Text(\"a\"), missing, null, Chart(1)])\n",
        &library,
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let children = root.children();
    assert_eq!(children.len(), 2);
    assert!(matches!(&children[0], Node::Component(component) if component.component() == "Text"));
    assert_eq!(children[1], Node::Value(Value::Null));
    assert_eq!(snapshot.unresolved(), ["missing"]);
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::UNKNOWN_COMPONENT
                && diagnostic.statement_id() == Some("root"))
    );
}
