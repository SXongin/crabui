//! Public-API tests for action-expression and state evaluation.

#[allow(dead_code)]
mod common;

use common::{load_library_text, load_validated_library};
use crabui::diagnostics::codes;
use crabui::parser::{ComponentInstance, EvaluatedAction, Node, parse};
use crabui::value::{Number, Object, Value};
use crabui::{DiagnosticSource, LibrarySpec, ValidatedLibrary};

fn as_component(node: &Node) -> &ComponentInstance {
    match node {
        Node::Component(component) => component,
        other => panic!("expected component node, got {other:?}"),
    }
}

fn as_action(node: &Node) -> &EvaluatedAction {
    match node {
        Node::Action(action) => action,
        other => panic!("expected action node, got {other:?}"),
    }
}

fn number(value: f64) -> Node {
    Node::Value(Value::Number(Number::new(value).expect("finite")))
}

fn string(value: &str) -> Node {
    Node::Value(Value::String(value.to_owned()))
}

fn root_children(snapshot: &crabui::ProgramSnapshot) -> Vec<ComponentInstance> {
    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    root.children()
        .iter()
        .map(|child| as_component(child).clone())
        .collect()
}

#[test]
fn builtin_actions_summarize_arguments_and_preserve_order() {
    let library = load_validated_library();
    let source = r#"$m = 7
$n = 1
root = Stack([bump, go, save, docs, run, many, atWrapped, late])
bump = Button("Bump", Action([@Set($m, 9)]))
go = Button("Go", Action([@Set($n, 5), @Reset($m, $n), @ToAssistant("done")]))
save = Button("Save", @ToAssistant("Saved", {id: $m}))
docs = Button("Docs", @OpenUrl("https://openui.com"))
step = Mutation("createTicket", {title: "Bug"})
run = Button("Run", Action([@Run(step), @ToAssistant("Created")]))
many = Button("Many", [@Set($n, 2), @ToAssistant("two")])
atWrapped = Button("At", @Action([@ToAssistant("at")]))
late = Button("Late", @Set($n, $late + 1))
$late = 4
"#;
    let snapshot = parse(source, &library);
    assert!(
        snapshot.diagnostics().is_empty(),
        "valid actions must not report diagnostics: {:?}",
        snapshot.diagnostics()
    );

    let children = root_children(&snapshot);

    let bump = as_action(children[0].prop("action").expect("bump action"));
    assert_eq!(bump.calls().len(), 1);
    assert_eq!(bump.calls()[0].name(), "Set");
    assert_eq!(bump.calls()[0].args(), &[string("$m"), number(9.0)]);

    let go = as_action(children[1].prop("action").expect("go action"));
    assert_eq!(
        go.calls()
            .iter()
            .map(|call| call.name())
            .collect::<Vec<_>>(),
        ["Set", "Reset", "ToAssistant"]
    );
    assert_eq!(go.calls()[0].args(), &[string("$n"), number(5.0)]);
    assert_eq!(go.calls()[1].args(), &[string("$m"), string("$n")]);
    assert_eq!(go.calls()[2].args(), &[string("done")]);

    let save = as_action(children[2].prop("action").expect("save action"));
    assert_eq!(save.calls().len(), 1);
    assert_eq!(save.calls()[0].name(), "ToAssistant");
    let mut context = Object::new();
    context.insert("id", Value::Number(Number::new(7.0).expect("finite")));
    assert_eq!(
        save.calls()[0].args(),
        &[string("Saved"), Node::Value(Value::Object(context))]
    );

    let docs = as_action(children[3].prop("action").expect("docs action"));
    assert_eq!(docs.calls().len(), 1);
    assert_eq!(docs.calls()[0].name(), "OpenUrl");
    assert_eq!(docs.calls()[0].args(), &[string("https://openui.com")]);

    let run = as_action(children[4].prop("action").expect("run action"));
    assert_eq!(
        run.calls()
            .iter()
            .map(|call| call.name())
            .collect::<Vec<_>>(),
        ["Run", "ToAssistant"]
    );
    assert_eq!(run.calls()[0].args(), &[string("step")]);
    assert_eq!(run.calls()[1].args(), &[string("Created")]);

    let many = match children[5].prop("action").expect("plain action list") {
        Node::Array(items) => items,
        other => panic!("plain action list must stay an array, got {other:?}"),
    };
    assert_eq!(many.len(), 2);
    let first = as_action(&many[0]);
    assert_eq!(first.calls().len(), 1);
    assert_eq!(first.calls()[0].name(), "Set");
    assert_eq!(first.calls()[0].args(), &[string("$n"), number(2.0)]);
    let second = as_action(&many[1]);
    assert_eq!(second.calls().len(), 1);
    assert_eq!(second.calls()[0].name(), "ToAssistant");
    assert_eq!(second.calls()[0].args(), &[string("two")]);

    let at_wrapped = as_action(children[6].prop("action").expect("at-wrapped action"));
    assert_eq!(at_wrapped.calls().len(), 1);
    assert_eq!(at_wrapped.calls()[0].name(), "ToAssistant");
    assert_eq!(at_wrapped.calls()[0].args(), &[string("at")]);

    let late = as_action(children[7].prop("action").expect("late action"));
    assert_eq!(late.calls()[0].name(), "Set");
    assert_eq!(late.calls()[0].args(), &[string("$n"), number(5.0)]);

    assert_eq!(
        snapshot.state_defaults().get("$m"),
        Some(&Value::Number(Number::new(7.0).expect("finite")))
    );
    assert_eq!(
        snapshot.state_defaults().get("$n"),
        Some(&Value::Number(Number::new(1.0).expect("finite")))
    );
    assert_eq!(
        snapshot.state_defaults().get("$late"),
        Some(&Value::Number(Number::new(4.0).expect("finite")))
    );
}

#[test]
fn query_and_mutation_references_use_pre_result_defaults() {
    let library = load_validated_library();
    let source = r#"$status = "open"
root = Stack([Table([Col("v", [tickets, mutation])])])
tickets = Query("listTickets", {status: $status}, {label: $status, rows: [{id: 1}]})
mutation = Mutation("createTicket", {title: "Bug"})
"#;
    let snapshot = parse(source, &library);
    assert!(
        snapshot.diagnostics().is_empty(),
        "query and mutation references must be quiet: {:?}",
        snapshot.diagnostics()
    );

    let root = as_component(snapshot.evaluated_tree().root().expect("root"));
    let table = as_component(&root.children()[0]);
    let columns = match table.prop("columns").expect("columns prop") {
        Node::Array(columns) => columns,
        other => panic!("expected columns array, got {other:?}"),
    };
    let col = as_component(&columns[0]);
    let data = match col.prop("data").expect("data prop") {
        Node::Array(items) => items,
        other => panic!("expected data array, got {other:?}"),
    };
    assert_eq!(data.len(), 2);

    let query_default = match &data[0] {
        Node::Value(Value::Object(object)) => object,
        other => panic!("expected query defaults object, got {other:?}"),
    };
    assert_eq!(
        query_default.get("label"),
        Some(&Value::String("open".to_owned()))
    );
    let rows = match query_default.get("rows") {
        Some(Value::Array(rows)) => rows,
        other => panic!("expected query default rows array, got {other:?}"),
    };
    assert_eq!(rows.len(), 1);
    let row = match &rows[0] {
        Value::Object(row) => row,
        other => panic!("expected row object, got {other:?}"),
    };
    assert_eq!(
        row.get("id"),
        Some(&Value::Number(Number::new(1.0).expect("finite")))
    );

    let mutation_default = match &data[1] {
        Node::Value(Value::Object(object)) => object,
        other => panic!("expected mutation default object, got {other:?}"),
    };
    let keys: Vec<&str> = mutation_default.keys().collect();
    assert_eq!(keys, ["status", "data", "error"]);
    assert_eq!(
        mutation_default.get("status"),
        Some(&Value::String("idle".to_owned()))
    );
    assert_eq!(mutation_default.get("data"), Some(&Value::Null));
    assert_eq!(mutation_default.get("error"), Some(&Value::Null));
}

#[test]
fn binding_props_preserve_metadata_and_declare_missing_state_as_null() {
    let library = load_validated_library();
    let source = r#"$seed = "kept"
root = Stack([search, select, echo])
search = Input("search", "Search", $query)
select = Select("pick", [SelectItem("a", "A")], $pick)
echo = Text($query == null ? "anon" : $query)
"#;
    let snapshot = parse(source, &library);
    assert!(
        snapshot.diagnostics().is_empty(),
        "valid bindings must be quiet: {:?}",
        snapshot.diagnostics()
    );
    let children = root_children(&snapshot);
    match children[0].prop("value").expect("input binding") {
        Node::Binding(binding) => assert_eq!(binding.name(), "$query"),
        other => panic!("expected binding metadata, got {other:?}"),
    }
    match children[1].prop("value").expect("select binding") {
        Node::Binding(binding) => assert_eq!(binding.name(), "$pick"),
        other => panic!("expected binding metadata, got {other:?}"),
    }
    assert_eq!(
        children[2].prop("text"),
        Some(&Node::Value(Value::String("anon".to_owned())))
    );
    assert_eq!(
        snapshot.state_defaults().get("$seed"),
        Some(&Value::String("kept".to_owned()))
    );
    assert_eq!(snapshot.state_defaults().get("$query"), Some(&Value::Null));
    assert_eq!(snapshot.state_defaults().get("$pick"), Some(&Value::Null));
}

#[test]
fn state_defaults_evaluate_in_source_order_and_missing_state_reads_are_null() {
    let library = load_validated_library();
    let source = r#"$a = $b + 1
$b = 2
$label = $missing == null ? "absent" : "present"
root = Stack([Text($a + ""), Text($label), Button("Go", @Set($target, $missing))])
"#;
    let snapshot = parse(source, &library);
    assert!(
        snapshot.diagnostics().is_empty(),
        "missing state reads must be quiet: {:?}",
        snapshot.diagnostics()
    );
    assert!(snapshot.unresolved().is_empty());

    let children = root_children(&snapshot);
    assert_eq!(
        children[0].prop("text"),
        Some(&Node::Value(Value::String("1".to_owned())))
    );
    assert_eq!(
        children[1].prop("text"),
        Some(&Node::Value(Value::String("absent".to_owned())))
    );
    let action = as_action(children[2].prop("action").expect("set action"));
    assert_eq!(action.calls().len(), 1);
    assert_eq!(action.calls()[0].name(), "Set");
    assert_eq!(
        action.calls()[0].args(),
        &[string("$target"), Node::Value(Value::Null)]
    );

    assert_eq!(
        snapshot.state_defaults().get("$a"),
        Some(&Value::Number(Number::new(1.0).expect("finite")))
    );
    assert_eq!(
        snapshot.state_defaults().get("$b"),
        Some(&Value::Number(Number::new(2.0).expect("finite")))
    );
    assert_eq!(
        snapshot.state_defaults().get("$label"),
        Some(&Value::String("absent".to_owned()))
    );
    assert_eq!(
        snapshot.state_defaults().get("$missing"),
        Some(&Value::Null)
    );
    assert!(snapshot.state_defaults().get("$target").is_none());
    assert_eq!(
        snapshot.state_defaults().keys().collect::<Vec<_>>(),
        ["$a", "$b", "$label", "$missing"]
    );
}

fn library_with_notify_action() -> ValidatedLibrary {
    let text = load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    value["schema"]["actions"]["Notify"] = serde_json::json!({
        "description": "Notify the host",
        "params": {
            "type": "object",
            "properties": {
                "message": { "type": "string" },
                "level": { "type": "string", "enum": ["info", "warn"], "default": "info" },
                "note": { "type": "string" }
            },
            "required": ["message"]
        }
    });
    value["actions"]["Notify"] = serde_json::json!({
        "signature": "Notify(message: string, level?: \"info\" | \"warn\", note?: string)",
        "description": "Notify the host"
    });
    LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

#[test]
fn custom_actions_resolve_params_in_schema_order_and_validate() {
    let library = library_with_notify_action();
    let source = r#"$message = "from state"
$level = "bogus"
root = Stack([copy, notify, defaults, runtimeValue, nullOptional, extra, runtimeInvalid, invalidOptional, invalidRequired, missing, nullRequired])
copy = Button("Copy", @CopyToClipboard("hello"))
notify = Button("Notify", @Notify("hi", "warn", "n"))
defaults = Button("Defaults", @Notify("hi"))
runtimeValue = Button("Runtime", @Notify($message))
nullOptional = Button("NullOptional", @Notify("hi", null, "n"))
extra = Button("Extra", @Notify("hi", null, "n", "dropped"))
runtimeInvalid = Button("RuntimeInvalid", @Notify("hi", $level))
invalidOptional = Button("InvalidOptional", @Notify("hi", "nope"))
invalidRequired = Button("InvalidRequired", @Notify(5))
missing = Button("Missing", @Notify())
nullRequired = Button("NullRequired", @Notify($unset))
"#;
    let snapshot = parse(source, &library);
    let children = root_children(&snapshot);

    let copy = as_action(children[0].prop("action").expect("copy action"));
    assert_eq!(copy.calls().len(), 1);
    assert_eq!(copy.calls()[0].name(), "CopyToClipboard");
    assert_eq!(copy.calls()[0].args(), &[string("hello")]);

    let notify = as_action(children[1].prop("action").expect("notify action"));
    assert_eq!(notify.calls()[0].name(), "Notify");
    assert_eq!(
        notify.calls()[0].args(),
        &[string("hi"), string("warn"), string("n")]
    );

    let defaults = as_action(children[2].prop("action").expect("defaults action"));
    assert_eq!(defaults.calls()[0].args(), &[string("hi"), string("info")]);

    let runtime_value = as_action(children[3].prop("action").expect("runtime value action"));
    assert_eq!(
        runtime_value.calls()[0].args(),
        &[string("from state"), string("info")]
    );

    let null_optional = as_action(children[4].prop("action").expect("null optional action"));
    assert_eq!(
        null_optional.calls()[0].args(),
        &[string("hi"), string("info"), string("n")]
    );

    let extra = as_action(children[5].prop("action").expect("extra action"));
    assert_eq!(
        extra.calls()[0].args(),
        &[string("hi"), string("info"), string("n")]
    );

    for (index, statement) in [
        (6usize, "runtimeInvalid"),
        (7, "invalidOptional"),
        (8, "invalidRequired"),
        (9, "missing"),
    ] {
        assert!(
            children[index].prop("action").is_none(),
            "{statement} must not produce an action prop"
        );
    }
    assert!(children[10].prop("action").is_none());

    let runtime_diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| {
            diagnostic.code() == codes::RUNTIME_ERROR
                && diagnostic.statement_id() == Some("runtimeInvalid")
        })
        .expect("runtime-error for runtime invalid custom action arg");
    assert_eq!(runtime_diagnostic.source(), DiagnosticSource::Runtime);
    assert!(
        runtime_diagnostic
            .path()
            .is_some_and(|path| path.ends_with("/level")),
        "expected /level path: {:?}",
        runtime_diagnostic.path()
    );

    let invalid_optional = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| {
            diagnostic.code() == codes::TYPE_MISMATCH
                && diagnostic.statement_id() == Some("invalidOptional")
        })
        .expect("type-mismatch for optional custom action arg");
    assert_eq!(invalid_optional.source(), DiagnosticSource::Parser);
    assert!(
        invalid_optional
            .path()
            .is_some_and(|path| path.ends_with("/level")),
        "expected /level path: {:?}",
        invalid_optional.path()
    );

    let invalid_required = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| {
            diagnostic.code() == codes::TYPE_MISMATCH
                && diagnostic.statement_id() == Some("invalidRequired")
        })
        .expect("type-mismatch for required custom action arg");
    assert!(
        invalid_required
            .path()
            .is_some_and(|path| path.ends_with("/message")),
        "expected /message path: {:?}",
        invalid_required.path()
    );

    let missing = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| {
            diagnostic.code() == codes::MISSING_REQUIRED
                && diagnostic.statement_id() == Some("missing")
        })
        .expect("missing-required for omitted action param");
    assert_eq!(missing.source(), DiagnosticSource::Parser);

    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.statement_id() != Some("nullRequired")),
        "required null action arg without default must be quiet: {:?}",
        snapshot.diagnostics()
    );
    assert_eq!(snapshot.state_defaults().get("$unset"), Some(&Value::Null));
}
