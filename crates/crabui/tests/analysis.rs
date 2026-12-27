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

fn library_with_one_of_props() -> crabui::ValidatedLibrary {
    let text = common::load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    for name in ["Picker", "SingleSlotPicker", "OverlapSlotPicker"] {
        value["schema"]["properties"][name] =
            serde_json::json!({"$ref": format!("#/$defs/{name}")});
        value["components"][name] = serde_json::json!({
            "signature": format!("{name}()"),
            "description": "Synthetic oneOf test component"
        });
    }
    value["schema"]["$defs"]["Picker"] = serde_json::json!({
        "type": "object",
        "description": "A picker with oneOf props",
        "properties": {
            "choice": {
                "oneOf": [
                    {"type": "string"},
                    {"type": ["string", "null"]}
                ]
            },
            "unique": {
                "oneOf": [
                    {"type": "string"},
                    {"type": "number"}
                ]
            }
        }
    });
    value["schema"]["$defs"]["SingleSlotPicker"] = serde_json::json!({
        "type": "object",
        "description": "A picker with a oneOf component slot",
        "properties": {
            "slot": {
                "oneOf": [
                    {"$ref": "#/$defs/Text"},
                    {"$ref": "#/$defs/Card"}
                ]
            }
        }
    });
    value["schema"]["$defs"]["OverlapSlotPicker"] = serde_json::json!({
        "type": "object",
        "description": "A picker with overlapping oneOf component slots",
        "properties": {
            "slot": {
                "oneOf": [
                    {"$ref": "#/$defs/Text"},
                    {"$ref": "#/$defs/Text"}
                ]
            }
        }
    });
    crabui::LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

#[test]
fn one_of_prop_schema_requires_exactly_one_alternative_match() {
    let library = library_with_one_of_props();

    let overlapping = parse("root = Picker(\"ab\")\n", &library);
    let root = as_component(overlapping.evaluated_tree().root().expect("root"));
    assert_eq!(root.component(), "Picker");
    assert!(root.prop("choice").is_none());
    let mismatches: Vec<_> = overlapping
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .collect();
    assert_eq!(mismatches.len(), 1);
    assert_eq!(mismatches[0].statement_id(), Some("root"));
    assert_eq!(mismatches[0].component(), Some("Picker"));
    assert_eq!(mismatches[0].path(), Some("/choice"));

    let none = parse("root = Picker(5)\n", &library);
    let root = as_component(none.evaluated_tree().root().expect("root"));
    assert_eq!(root.component(), "Picker");
    assert!(root.prop("choice").is_none());
    assert!(none.diagnostics().iter().any(|diagnostic| {
        diagnostic.code() == codes::TYPE_MISMATCH
            && diagnostic.path() == Some("/choice")
            && diagnostic.component() == Some("Picker")
    }));

    let null_only = parse("root = Picker(null)\n", &library);
    let root = as_component(null_only.evaluated_tree().root().expect("root"));
    assert_eq!(root.component(), "Picker");
    assert!(
        null_only
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::TYPE_MISMATCH)
    );

    let single_string = parse("root = Picker(\"ab\", \"only-string\")\n", &library);
    let root = as_component(single_string.evaluated_tree().root().expect("root"));
    assert_eq!(
        root.prop("unique"),
        Some(&Node::Value(Value::String("only-string".to_owned())))
    );
    assert_eq!(
        single_string
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
            .count(),
        1
    );

    let single_number = parse("root = Picker(\"ab\", 7)\n", &library);
    let root = as_component(single_number.evaluated_tree().root().expect("root"));
    assert_eq!(
        root.prop("unique"),
        Some(&Node::Value(Value::from_f64(7.0)))
    );

    let zero = parse("root = Picker(\"ab\", true)\n", &library);
    let root = as_component(zero.evaluated_tree().root().expect("root"));
    assert!(root.prop("unique").is_none());
    let paths: Vec<_> = zero
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .filter_map(|diagnostic| diagnostic.path())
        .collect();
    assert_eq!(paths, ["/choice", "/unique"]);

    let slot_single = parse("root = SingleSlotPicker(Text(\"ok\"))\n", &library);
    let root = as_component(slot_single.evaluated_tree().root().expect("root"));
    assert!(root.prop("slot").is_some());
    assert!(
        slot_single
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::TYPE_MISMATCH)
    );
    let slot_miss = parse("root = SingleSlotPicker(Stack([]))\n", &library);
    let root = as_component(slot_miss.evaluated_tree().root().expect("root"));
    assert!(root.prop("slot").is_none());
    assert!(slot_miss.diagnostics().iter().any(|diagnostic| {
        diagnostic.code() == codes::TYPE_MISMATCH && diagnostic.path() == Some("/slot")
    }));
    let slot_overlap = parse("root = OverlapSlotPicker(Text(\"ok\"))\n", &library);
    let root = as_component(slot_overlap.evaluated_tree().root().expect("root"));
    assert!(root.prop("slot").is_none());
    assert!(slot_overlap.diagnostics().iter().any(|diagnostic| {
        diagnostic.code() == codes::TYPE_MISMATCH && diagnostic.path() == Some("/slot")
    }));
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
    let legacy_diagnostic = legacy
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::MISSING_REQUIRED)
        .expect("declared required prop with default still reports missing-required");
    assert_eq!(legacy_diagnostic.statement_id(), Some("l"));
    assert_eq!(legacy_diagnostic.component(), Some("Legacy"));
    assert_eq!(legacy_diagnostic.path(), Some("/extra"));
    assert_eq!(
        legacy_diagnostic.hint(),
        Some("Signature: Legacy(label*, extra*). * marks required")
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
fn component_only_slots_accept_any_component_but_reject_data() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([s])\ns = Select(\"x\", [SelectItem(\"a\", \"A\"), Text(\"ok\"), 5, null])\n",
        &library,
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let select = as_component(&root.children()[0]);
    let items = match select.prop("items").expect("items prop") {
        Node::Array(items) => items.clone(),
        other => panic!("expected items array, got {other:?}"),
    };
    assert_eq!(items.len(), 3);
    assert!(
        matches!(&items[0], Node::Component(component) if component.component() == "SelectItem")
    );
    assert!(matches!(&items[1], Node::Component(component) if component.component() == "Text"));
    assert_eq!(items[2], Node::Value(Value::Null));
    let mismatches: Vec<_> = snapshot
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .collect();
    assert_eq!(mismatches.len(), 1);
    assert!(mismatches.iter().all(|diagnostic| {
        diagnostic.statement_id() == Some("s") && diagnostic.component() == Some("Select")
    }));
    assert_eq!(mismatches[0].path(), Some("/items/2"));
}

#[test]
fn direct_component_slot_accepts_any_component_and_rejects_data() {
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

    let other_component = parse("root = Stack([p])\np = Panel(Card(\"T\"))\n", &library);
    let root = as_component(other_component.evaluated_tree().root().expect("root"));
    let panel = as_component(&root.children()[0]);
    assert!(panel.prop("content").is_some_and(|node| {
        matches!(node, Node::Component(child) if child.component() == "Card")
    }));
    assert!(
        other_component
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::TYPE_MISMATCH)
    );

    let valid = parse("root = Stack([p])\np = Panel(Text(\"ok\"))\n", &library);
    let root = as_component(valid.evaluated_tree().root().expect("root"));
    let panel = as_component(&root.children()[0]);
    assert!(panel.prop("content").is_some_and(|node| {
        matches!(node, Node::Component(child) if child.component() == "Text")
    }));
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

#[test]
fn unresolved_ternary_condition_omits_selected_branch_in_arrays_and_components() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([missing ? Text(\"A\") : Text(\"B\"), (missing == null) ? Text(\"C\") : Text(\"D\"), true ? (missing ? Text(\"E\") : Text(\"F\")) : Text(\"G\"), false ? Text(\"H\") : (missing ? Text(\"I\") : Text(\"J\")), true ? Text(\"ok\") : Text(\"no\")])\n",
        &library,
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let children = root.children();
    assert_eq!(children.len(), 1);
    let kept = as_component(&children[0]);
    assert_eq!(kept.component(), "Text");
    assert_eq!(
        kept.prop("text"),
        Some(&Node::Value(Value::String("ok".to_owned())))
    );
    assert_eq!(snapshot.unresolved(), ["missing"]);
}

fn library_without_root() -> crabui::ValidatedLibrary {
    let text = common::load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    value.as_object_mut().expect("object").remove("root");
    crabui::LibrarySpec::from_json_value(value)
        .expect("library spec without root")
        .validate()
        .expect("valid library without root")
}

#[test]
fn entry_selection_handles_ternary_state_first_unresolved_and_non_component_roots() {
    let library = load_validated_library();

    let ternary = parse(
        "$dark = false\nroot = $dark\n  ? darkPage\n  : lightPage\ndarkPage = Card(\"Dark\")\nlightPage = Card(\"Light\")\n",
        &library,
    );
    assert_eq!(ternary.entry(), Some("root"));
    let root = as_component(ternary.evaluated_tree().root().expect("root"));
    assert_eq!(root.component(), "Card");
    assert_eq!(
        root.prop("title"),
        Some(&Node::Value(Value::String("Light".to_owned())))
    );
    assert!(
        ternary
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::NO_ROOT)
    );

    let state_first = parse("$tab = \"a\"\npage = Stack([Text(\"A\")])\n", &library);
    assert_eq!(state_first.entry(), Some("page"));
    assert_eq!(
        state_first.state_defaults().get("$tab"),
        Some(&Value::String("a".to_owned()))
    );
    let warning = state_first
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::NO_ROOT)
        .expect("fallback no-root diagnostic");
    assert_eq!(warning.source(), crabui::DiagnosticSource::Parser);
    assert_eq!(
        warning.severity(),
        Some(crabui::diagnostics::DiagnosticSeverity::Warning)
    );

    let state_named_page = parse("$page = Stack([])\nbody = Text(\"Body\")\n", &library);
    assert_eq!(state_named_page.entry(), None);
    assert!(state_named_page.evaluated_tree().root().is_none());
    assert!(
        state_named_page
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::NO_ROOT
                && diagnostic.severity().is_none()
                && diagnostic.source() == crabui::DiagnosticSource::Parser)
    );

    let non_component = parse("root = \"hello\"\n", &library);
    assert_eq!(non_component.entry(), Some("root"));
    assert!(non_component.evaluated_tree().root().is_none());
    let fatal = non_component
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::NO_ROOT)
        .expect("fatal no-root diagnostic");
    assert_eq!(fatal.source(), crabui::DiagnosticSource::Runtime);
    assert_eq!(fatal.severity(), None);

    let ternary_non_component = parse(
        "$dark = false\nroot = $dark ? darkPage : lightPage\ndarkPage = Card(\"Dark\")\nlightPage = \"plain\"\n",
        &library,
    );
    assert_eq!(ternary_non_component.entry(), Some("root"));
    assert!(ternary_non_component.evaluated_tree().root().is_none());
    let fatal = ternary_non_component
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::NO_ROOT)
        .expect("ternary fatal no-root");
    assert_eq!(fatal.source(), crabui::DiagnosticSource::Runtime);
    assert_eq!(fatal.severity(), None);

    let unresolved_root = parse("root = main\nother = Stack([Text(\"x\")])\n", &library);
    assert_eq!(unresolved_root.entry(), Some("root"));
    assert!(unresolved_root.evaluated_tree().root().is_none());
    assert_eq!(unresolved_root.unresolved(), ["main"]);
    assert_eq!(unresolved_root.orphans(), ["other"]);
    assert!(
        unresolved_root
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::NO_ROOT
                && diagnostic.source() == crabui::DiagnosticSource::Runtime
                && diagnostic.severity().is_none())
    );

    let no_fallback = parse("title = Text(\"Orders\")\n", &library);
    assert_eq!(no_fallback.entry(), None);
    assert!(no_fallback.evaluated_tree().root().is_none());
    assert!(no_fallback.orphans().is_empty());
    let fatal = no_fallback
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::NO_ROOT)
        .expect("no entry no-root");
    assert_eq!(fatal.source(), crabui::DiagnosticSource::Parser);
    assert_eq!(fatal.severity(), None);

    let no_library_root = library_without_root();
    let only_root_statement = parse("page = Stack([])\n", &no_library_root);
    assert_eq!(only_root_statement.entry(), None);
    assert!(only_root_statement.evaluated_tree().root().is_none());
    assert!(
        only_root_statement
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::NO_ROOT)
    );
}

#[test]
fn references_cycles_duplicates_and_query_mutation_reachability_follow_the_program_model() {
    let library = load_validated_library();

    let cycle = parse(
        "root = Stack([a])\na = Card(\"A\", [b])\nb = Card(\"B\", [a])\n",
        &library,
    );
    assert_eq!(cycle.unresolved(), ["a"]);
    let root = as_component(cycle.evaluated_tree().root().expect("root"));
    let a = as_component(&root.children()[0]);
    let b = as_component(&a.children()[0]);
    assert!(b.children().is_empty());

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

    let duplicate_state_then_query = parse(
        "$z = 1\n$z = Query(\"tool\", {}, {})\nroot = Stack([])\n",
        &library,
    );
    assert_eq!(
        duplicate_state_then_query
            .statements()
            .iter()
            .find(|statement| statement.name() == "$z")
            .expect("first $z")
            .kind(),
        crabui::StatementKind::State
    );
    assert_eq!(
        duplicate_state_then_query
            .statements()
            .iter()
            .filter(|statement| statement.name() == "$z")
            .nth(1)
            .expect("second $z")
            .kind(),
        crabui::StatementKind::Query
    );
    assert!(
        duplicate_state_then_query
            .state_defaults()
            .get("$z")
            .is_none()
    );
    assert_eq!(duplicate_state_then_query.orphans(), Vec::<String>::new());

    let query_reachability = parse(
        "root = Stack([])\ndata = Query(\"list\", { filter: helper }, {})\nhelper = Text(\"h\")\n",
        &library,
    );
    assert_eq!(query_reachability.orphans(), Vec::<String>::new());
    assert_eq!(
        query_reachability
            .statements()
            .iter()
            .find(|statement| statement.name() == "data")
            .expect("data statement")
            .kind(),
        crabui::StatementKind::Query
    );

    let mutation_reachability = parse(
        "root = Stack([])\nsave = Mutation(\"save\", { value: payload })\npayload = Text(\"p\")\n",
        &library,
    );
    assert_eq!(mutation_reachability.orphans(), Vec::<String>::new());
    assert_eq!(
        mutation_reachability
            .statements()
            .iter()
            .find(|statement| statement.name() == "save")
            .expect("save statement")
            .kind(),
        crabui::StatementKind::Mutation
    );

    let query_unresolved = parse(
        "root = Stack([])\ndata = Query(\"list\", { filter: missing }, {})\n",
        &library,
    );
    assert_eq!(query_unresolved.unresolved(), ["missing"]);
    assert_eq!(query_unresolved.orphans(), Vec::<String>::new());

    let state_not_orphan = parse("$keep = 1\nroot = Stack([])\n", &library);
    assert_eq!(state_not_orphan.orphans(), Vec::<String>::new());
    let state_dependency = parse(
        "root = Stack([])\n$count = initial\ninitial = 42\n",
        &library,
    );
    assert_eq!(state_dependency.orphans(), Vec::<String>::new());
    assert_eq!(
        state_dependency.state_defaults().get("$count"),
        Some(&Value::from_f64(42.0))
    );
    let query_not_orphan = parse(
        "root = Stack([])\ndata = Query(\"list\", {}, {})\n",
        &library,
    );
    assert_eq!(query_not_orphan.orphans(), Vec::<String>::new());
}

#[test]
fn grouped_whole_right_side_query_and_mutation_keep_their_kinds() {
    let library = load_validated_library();
    let snapshot = parse(
        "$q = (Query(\"tool\", {}, {}))\nm = (Mutation(\"tool\", {}))\nroot = Stack([])\n",
        &library,
    );
    let kinds: Vec<_> = snapshot
        .statements()
        .iter()
        .map(|statement| statement.kind())
        .collect();
    assert_eq!(
        kinds,
        [
            crabui::StatementKind::Query,
            crabui::StatementKind::Mutation,
            crabui::StatementKind::Value
        ]
    );
}

#[test]
fn diagnostics_are_deterministic_and_ordered_by_statement_path_and_code() {
    let library = load_validated_library();
    let source = "root = Stack([\"bad\", card, 5])\ncard = Card(null)\n";
    let first = parse(source, &library);
    let second = parse(source, &library);
    assert_eq!(first, second);
    let projected: Vec<(&str, Option<&str>, Option<&str>)> = first
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code(),
                diagnostic.statement_id(),
                diagnostic.path(),
            )
        })
        .collect();
    assert_eq!(
        projected,
        [
            ("type-mismatch", Some("root"), Some("/children/0")),
            ("type-mismatch", Some("root"), Some("/children/1")),
            ("null-required", Some("card"), Some("/title")),
        ]
    );
}

#[test]
fn diagnostic_hints_list_signatures_available_components_and_functions() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([@Nope(1), Chart(1), Metric(\"Revenue\")])\n",
        &library,
    );
    let unknown_function = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::UNKNOWN_FUNCTION)
        .expect("unknown-function diagnostic");
    let hint = unknown_function.hint().expect("unknown-function hint");
    assert!(hint.contains("@Count"));
    assert!(hint.contains("@Upper"));
    assert!(hint.contains("@ToAssistant"));
    assert!(hint.contains("@CopyToClipboard"));

    let unknown_component = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::UNKNOWN_COMPONENT)
        .expect("unknown-component diagnostic");
    let hint = unknown_component.hint().expect("unknown-component hint");
    for component in ["Stack", "Card", "Text", "Metric", "SelectItem"] {
        assert!(
            hint.contains(component),
            "hint {hint:?} missing {component}"
        );
    }

    let missing = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::MISSING_REQUIRED)
        .expect("missing-required diagnostic");
    assert_eq!(
        missing.hint(),
        Some("Signature: Metric(label*, value*). * marks required")
    );
}

#[test]
fn each_loop_variables_do_not_resolve_to_statements_or_create_orphans() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([Table([c])])\nc = Col(\"x\", @Each([1, 2], \"item\", item + 1))\nitem = Text(\"unused\")\n",
        &library,
    );
    assert!(
        snapshot.unresolved().is_empty(),
        "loop variable must not be unresolved: {:?}",
        snapshot.unresolved()
    );
    assert_eq!(
        snapshot.orphans(),
        ["item"],
        "a statement shadowed by a loop variable is still an orphan"
    );
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let table = as_component(&root.children()[0]);
    let columns = match table.prop("columns").expect("columns") {
        Node::Array(items) => items,
        other => panic!("expected columns array, got {other:?}"),
    };
    let col = as_component(&columns[0]);
    assert_eq!(
        col.prop("data"),
        Some(&Node::Array(vec![
            Node::Value(Value::Number(crabui::Number::new(2.0).expect("finite"))),
            Node::Value(Value::Number(crabui::Number::new(3.0).expect("finite"))),
        ]))
    );
}

#[test]
fn unknown_component_in_computed_expression_stays_in_tree_and_renders_nothing() {
    let library = load_validated_library();

    let ternary_text = parse(
        "$flag = true\nt = Text($flag ? Chart(1) : \"hi\")\nroot = Stack([t])\n",
        &library,
    );
    let root = as_component(ternary_text.evaluated_tree().root().expect("root"));
    assert_eq!(root.children().len(), 1);
    let text = as_component(&root.children()[0]);
    assert_eq!(text.component(), "Text");
    assert_eq!(text.prop("text"), Some(&Node::Value(Value::Null)));
    assert!(
        ternary_text
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::UNKNOWN_COMPONENT
                && diagnostic.statement_id() == Some("t")
                && diagnostic.component() == Some("Chart"))
    );
    assert!(
        ternary_text
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::MISSING_REQUIRED
                && diagnostic.code() != codes::NULL_REQUIRED
                && diagnostic.code() != codes::TYPE_MISMATCH),
        "unknown component in a computed expression must not cascade fill errors: {:?}",
        ternary_text.diagnostics()
    );

    let string_join = parse("root = Stack([Text(\"x\" + Chart(1))])\n", &library);
    let root = as_component(string_join.evaluated_tree().root().expect("root"));
    let text = as_component(&root.children()[0]);
    assert_eq!(
        text.prop("text"),
        Some(&Node::Value(Value::String("x".to_owned())))
    );
    assert!(
        string_join
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::UNKNOWN_COMPONENT)
    );

    let stack_child = parse(
        "$flag = true\nroot = Stack([$flag ? Chart(1) : Text(\"hi\")])\n",
        &library,
    );
    let root = as_component(stack_child.evaluated_tree().root().expect("root"));
    assert_eq!(root.children(), &[Node::Value(Value::Null)]);
    assert!(
        stack_child
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::UNKNOWN_COMPONENT
                && diagnostic.statement_id() == Some("root"))
    );
    assert!(
        stack_child
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::MISSING_REQUIRED
                && diagnostic.code() != codes::TYPE_MISMATCH)
    );

    let value_position = parse("root = Stack([Chart(1)])\n", &library);
    let root = as_component(value_position.evaluated_tree().root().expect("root"));
    assert!(root.children().is_empty());
    assert!(
        value_position
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::UNKNOWN_COMPONENT)
    );
}

fn library_with_constrained_slots() -> crabui::ValidatedLibrary {
    let text = common::load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    for (name, description) in [
        (
            "ConstrainedSlotPicker",
            "A picker with constrained component slots",
        ),
        (
            "MetadataSlotPicker",
            "A picker with a metadata-only component slot",
        ),
        (
            "AnyOfSlotPicker",
            "A picker with a pure anyOf component slot",
        ),
    ] {
        value["schema"]["properties"][name] =
            serde_json::json!({"$ref": format!("#/$defs/{name}")});
        value["components"][name] = serde_json::json!({
            "signature": format!("{name}()"),
            "description": description
        });
    }
    value["schema"]["$defs"]["ConstrainedSlotPicker"] = serde_json::json!({
        "type": "object",
        "description": "A picker with constrained component slots",
        "properties": {
            "typed": {"$ref": "#/$defs/Text", "type": "string"},
            "enumerated": {"$ref": "#/$defs/Text", "enum": ["data"]},
            "constant": {"$ref": "#/$defs/Text", "const": "data"}
        }
    });
    value["schema"]["$defs"]["MetadataSlotPicker"] = serde_json::json!({
        "type": "object",
        "description": "A picker with a metadata-only component slot",
        "properties": {
            "slot": {
                "$ref": "#/$defs/Text",
                "description": "metadata does not constrain the slot"
            }
        }
    });
    value["schema"]["$defs"]["AnyOfSlotPicker"] = serde_json::json!({
        "type": "object",
        "description": "A picker with a pure anyOf component slot",
        "properties": {
            "slot": {
                "anyOf": [
                    {"$ref": "#/$defs/Text"},
                    {"$ref": "#/$defs/Card"}
                ]
            }
        }
    });
    crabui::LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

#[test]
fn component_slot_shortcut_respects_sibling_constraints_and_keeps_pure_slots() {
    let library = library_with_constrained_slots();

    let constrained = parse(
        "root = ConstrainedSlotPicker(Text(\"a\"), Text(\"b\"), Text(\"c\"))\n",
        &library,
    );
    let root = as_component(constrained.evaluated_tree().root().expect("root"));
    assert_eq!(root.component(), "ConstrainedSlotPicker");
    assert!(root.prop("typed").is_none());
    assert!(root.prop("enumerated").is_none());
    assert!(root.prop("constant").is_none());
    let mut mismatch_paths: Vec<_> = constrained
        .diagnostics()
        .iter()
        .filter(|diagnostic| {
            diagnostic.code() == codes::TYPE_MISMATCH
                && diagnostic.statement_id() == Some("root")
                && diagnostic.component() == Some("ConstrainedSlotPicker")
        })
        .filter_map(|diagnostic| diagnostic.path())
        .collect();
    mismatch_paths.sort_unstable();
    assert_eq!(mismatch_paths, ["/constant", "/enumerated", "/typed"]);

    let metadata = parse("root = MetadataSlotPicker(Card(\"x\"))\n", &library);
    let root = as_component(metadata.evaluated_tree().root().expect("root"));
    assert!(root.prop("slot").is_some_and(|node| {
        matches!(node, Node::Component(component) if component.component() == "Card")
    }));
    assert!(
        metadata
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::TYPE_MISMATCH)
    );

    let any_of = parse("root = AnyOfSlotPicker(Stack([]))\n", &library);
    let root = as_component(any_of.evaluated_tree().root().expect("root"));
    assert!(root.prop("slot").is_some_and(|node| {
        matches!(node, Node::Component(component) if component.component() == "Stack")
    }));
    assert!(
        any_of
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::TYPE_MISMATCH)
    );

    let data = parse("root = AnyOfSlotPicker(\"plain\")\n", &library);
    let root = as_component(data.evaluated_tree().root().expect("root"));
    assert!(root.prop("slot").is_none());
    assert!(data.diagnostics().iter().any(|diagnostic| {
        diagnostic.code() == codes::TYPE_MISMATCH && diagnostic.path() == Some("/slot")
    }));
}

fn library_with_object_prop() -> crabui::ValidatedLibrary {
    let text = common::load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    value["schema"]["properties"]["PayloadBox"] = serde_json::json!({"$ref": "#/$defs/PayloadBox"});
    value["schema"]["$defs"]["PayloadBox"] = serde_json::json!({
        "type": "object",
        "description": "A component with a structured object prop",
        "properties": {
            "payload": {
                "type": "object",
                "properties": {"qty": {"type": "number"}},
                "required": ["qty"],
                "additionalProperties": false
            }
        }
    });
    value["components"]["PayloadBox"] = serde_json::json!({
        "signature": "PayloadBox()",
        "description": "A component with a structured object prop"
    });
    crabui::LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

#[test]
fn component_object_prop_schema_validates_nested_properties() {
    let library = library_with_object_prop();

    let valid = parse("root = PayloadBox({qty: 2})\n", &library);
    let root = as_component(valid.evaluated_tree().root().expect("root"));
    assert!(root.prop("payload").is_some());
    assert!(
        valid
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::TYPE_MISMATCH)
    );

    for source in [
        "root = PayloadBox({qty: \"bad\"})\n",
        "root = PayloadBox({})\n",
        "root = PayloadBox({qty: 1, extra: true})\n",
    ] {
        let invalid = parse(source, &library);
        let root = as_component(invalid.evaluated_tree().root().expect("root"));
        assert!(root.prop("payload").is_none(), "{source}");
        assert!(
            invalid.diagnostics().iter().any(|diagnostic| {
                diagnostic.code() == codes::TYPE_MISMATCH && diagnostic.path() == Some("/payload")
            }),
            "expected /payload type-mismatch for {source}: {:?}",
            invalid.diagnostics()
        );
    }
}

fn library_with_integer_prop() -> crabui::ValidatedLibrary {
    let text = common::load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    value["schema"]["properties"]["IntegerBox"] = serde_json::json!({"$ref": "#/$defs/IntegerBox"});
    value["schema"]["$defs"]["IntegerBox"] = serde_json::json!({
        "type": "object",
        "description": "A component with an integer prop",
        "properties": {"value": {"type": "integer"}}
    });
    value["components"]["IntegerBox"] = serde_json::json!({
        "signature": "IntegerBox()",
        "description": "A component with an integer prop"
    });
    crabui::LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

#[test]
fn component_integer_prop_rejects_fractional_numbers() {
    let library = library_with_integer_prop();

    for valid in [0.0, -2.0, 3.0] {
        let source = format!("root = IntegerBox({valid})\n");
        let snapshot = parse(&source, &library);
        let root = as_component(snapshot.evaluated_tree().root().expect("root"));
        assert!(root.prop("value").is_some(), "{source}");
        assert!(
            snapshot
                .diagnostics()
                .iter()
                .all(|diagnostic| diagnostic.code() != codes::TYPE_MISMATCH),
            "{source}: {:?}",
            snapshot.diagnostics()
        );
    }

    let invalid = parse("root = IntegerBox(1.5)\n", &library);
    let root = as_component(invalid.evaluated_tree().root().expect("root"));
    assert!(root.prop("value").is_none());
    assert!(invalid.diagnostics().iter().any(|diagnostic| {
        diagnostic.code() == codes::TYPE_MISMATCH && diagnostic.path() == Some("/value")
    }));
}
