//! Public-API tests for action-expression and state evaluation.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::parser::{ComponentInstance, EvaluatedAction, Node, parse};
use crabui::value::{Number, Object, Value};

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
