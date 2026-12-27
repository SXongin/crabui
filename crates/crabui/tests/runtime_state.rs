//! Public-API tests for runtime state, pristine markers, and field updates.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    PersistedMessageState, Runtime, RuntimeConfig, RuntimeMode, Value,
};

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

#[test]
fn state_defaults_follow_source_order_pristine_replacement_and_never_delete_keys() {
    let library = load_validated_library();
    let runtime = Runtime::new(library, RuntimeConfig::default()).expect("valid runtime");
    let source = "$a = $b + 1\n$b = 2\n$label = $missing == null ? \"absent\" : \"present\"\nroot = Stack([Text($a + \"\"), Text($label)])\n";
    let (mut session, outcome) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(outcome.mode, RuntimeMode::Ready);
    assert_eq!(outcome.revision, 0);
    let state = session.snapshot().state();
    assert_eq!(
        state.keys().collect::<Vec<_>>(),
        ["$a", "$b", "$label", "$missing"]
    );
    assert_eq!(
        state.get("$a"),
        Some(&Value::Number(crabui::Number::new(1.0).expect("finite")))
    );
    assert_eq!(
        state.get("$b"),
        Some(&Value::Number(crabui::Number::new(2.0).expect("finite")))
    );
    assert_eq!(state.get("$label"), Some(&string("absent")));
    assert_eq!(state.get("$missing"), Some(&Value::Null));

    let replaced = session.replace_source(
        "$a = $b + 1\n$b = 10\n$label = $missing == null ? \"absent\" : \"present\"\nroot = Stack([Text($a + \"\"), Text($label)])\n",
    );
    assert_eq!(replaced.revision, 1);
    assert_eq!(
        session.snapshot().state().get("$a"),
        Some(&Value::Number(crabui::Number::new(1.0).expect("finite")))
    );
    assert_eq!(
        session.snapshot().state().get("$b"),
        Some(&Value::Number(crabui::Number::new(10.0).expect("finite")))
    );

    let edited = session.apply_edit("$b = null\n");
    assert_eq!(edited.revision, 2);
    assert_eq!(
        session.snapshot().state().get("$b"),
        Some(&Value::Number(crabui::Number::new(10.0).expect("finite"))),
        "removing a state declaration must not delete the stored key"
    );
    assert_eq!(
        session.snapshot().state_defaults().get("$b"),
        Some(&Value::Number(crabui::Number::new(10.0).expect("finite")))
    );
}

#[test]
fn persisted_state_round_trips_and_reopens_as_non_pristine() {
    let library = load_validated_library();
    let runtime = Runtime::new(library, RuntimeConfig::default()).expect("valid runtime");
    let old = "$v = \"old\"\nroot = Text($v)\n";
    let new = "$v = \"new\"\nroot = Text($v)\n";

    let (session, _) = runtime.ready(old, PersistedMessageState::default());
    assert_eq!(session.snapshot().state().get("$v"), Some(&string("old")));
    let persisted = session.persisted_state();
    let json = serde_json::to_string(&persisted).expect("serialize persisted state");
    let restored: PersistedMessageState =
        serde_json::from_str(&json).expect("deserialize persisted state");
    assert_eq!(restored, persisted);

    let (mut reopened, _) = runtime.ready(new, restored);
    assert_eq!(
        reopened.snapshot().state().get("$v"),
        Some(&string("old")),
        "loaded persisted values are non-pristine and must not be overwritten by defaults"
    );
    let root = reopened
        .snapshot()
        .evaluated_tree()
        .root()
        .expect("reopened root");
    let text = match root {
        crabui::Node::Component(text) if text.component() == "Text" => text,
        other => panic!("expected Text root, got {other:?}"),
    };
    assert_eq!(text.prop("text"), Some(&crabui::Node::Value(string("old"))));

    let replaced = reopened.replace_source("$v = \"replacement\"\nroot = Text($v)\n");
    assert_eq!(replaced.revision, 1);
    assert_eq!(
        reopened.snapshot().state().get("$v"),
        Some(&string("old")),
        "explicitly loaded state stays fixed across source replacement"
    );
}
