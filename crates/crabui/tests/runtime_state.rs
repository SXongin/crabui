//! Public-API tests for runtime state, pristine markers, and field updates.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{PersistedMessageState, Runtime, RuntimeConfig, RuntimeMode, Value};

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

fn reference_runtime() -> Runtime {
    let library = load_validated_library();
    let mut config = RuntimeConfig::default();
    config.profile = crabui::RuntimeProfile::reference();
    Runtime::new(library, config).expect("valid runtime")
}

fn target(path: &str) -> crabui::InstancePath {
    path.parse().expect("valid instance path")
}

fn tree_text_at(node: &crabui::Node, path: &str) -> Option<Value> {
    match node {
        crabui::Node::Component(component) => {
            if component.path().as_str() == path {
                return match component.prop("text") {
                    Some(crabui::Node::Value(value)) => Some(value.clone()),
                    _ => None,
                };
            }
            for prop in component.props() {
                if let Some(value) = tree_text_at(prop.value(), path) {
                    return Some(value);
                }
            }
            None
        }
        crabui::Node::Array(items) => items.iter().find_map(|item| tree_text_at(item, path)),
        crabui::Node::Object(entries) => entries
            .iter()
            .find_map(|(_, value)| tree_text_at(value, path)),
        _ => None,
    }
}

#[test]
fn field_change_updates_bound_state_tree_and_page_field_view() {
    let runtime = reference_runtime();
    let source = "$query = \"\"\nroot = Stack([search, Text(\"You typed: \" + $query)])\nsearch = Input(\"search\", \"Search\", $query)\n";
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());

    let fields = session.snapshot().field_values();
    assert_eq!(fields.len(), 1);
    let field = &fields[0];
    assert_eq!(field.instance_path().as_str(), "root.children[0]");
    assert_eq!(field.name(), "search");
    assert_eq!(field.component_type(), "input");
    assert_eq!(field.value(), &string(""));
    let path = field.instance_path().clone();

    let changed = session.dispatch(crabui::Command::FieldChange {
        target: path.clone(),
        value: string("late"),
    });
    assert_eq!(changed.mode, RuntimeMode::Ready);
    assert_eq!(changed.revision, 1);
    assert!(changed.effects.is_empty());
    assert!(changed.events.is_empty());
    assert_eq!(
        session.snapshot().state().get("$query"),
        Some(&string("late"))
    );
    let fields = session.snapshot().field_values();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].value(), &string("late"));
    assert_eq!(
        tree_text_at(
            session.snapshot().evaluated_tree().root().expect("root"),
            "root.children[1]",
        ),
        Some(string("You typed: late"))
    );

    let replaced = session.replace_source(
        "$query = \"other\"\nroot = Stack([search, Text(\"You typed: \" + $query)])\nsearch = Input(\"search\", \"Search again\", $query)\n",
    );
    assert_eq!(replaced.revision, 2);
    assert_eq!(
        session.snapshot().state().get("$query"),
        Some(&string("late"))
    );
    assert_eq!(
        session.snapshot().field_values()[0].value(),
        &string("late")
    );
    assert_eq!(
        tree_text_at(
            session.snapshot().evaluated_tree().root().expect("root"),
            "root.children[1]",
        ),
        Some(string("You typed: late"))
    );

    let edited = session.apply_edit("search = Input(\"search\", \"Edited\", $query)\n");
    assert_eq!(edited.revision, 3);
    assert_eq!(
        session.snapshot().field_values()[0].value(),
        &string("late")
    );
}

#[test]
fn field_change_synchronizes_sibling_bound_field_slots_across_source_replacement() {
    let runtime = reference_runtime();
    let source = "$query = \"\"\nroot = Stack([search, alias, note, Text(\"You typed: \" + $query)])\nsearch = Input(\"search\", \"Search\", $query)\nalias = Input(\"alias\", \"Alias\", $query)\nnote = Input(\"note\", \"Note\", \"literal\")\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    assert_eq!(session.snapshot().field_values().len(), 3);

    let changed = session.dispatch(crabui::Command::FieldChange {
        target: target("root.children[0]"),
        value: string("late"),
    });
    assert_eq!(changed.mode, RuntimeMode::Ready);
    assert_eq!(changed.revision, 1);
    assert!(changed.diagnostics.is_empty(), "{:?}", changed.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$query"),
        Some(&string("late"))
    );
    let fields = session.snapshot().field_values();
    assert_eq!(fields[0].value(), &string("late"));
    assert_eq!(fields[1].value(), &string("late"));
    assert_eq!(fields[2].value(), &string("literal"));

    let replaced = session.replace_source(
        "$query = \"other\"\nroot = Stack([search, alias, note, Text(\"You typed: \" + $query)])\nsearch = Input(\"search\", \"Search\", $query)\nalias = Input(\"alias\", \"Alias\", \"fallback\")\nnote = Input(\"note\", \"Note\", \"updated literal\")\n",
    );
    assert_eq!(replaced.revision, 2);
    assert_eq!(
        session.snapshot().state().get("$query"),
        Some(&string("late"))
    );
    let fields = session.snapshot().field_values();
    assert_eq!(fields[0].name(), "search");
    assert_eq!(fields[1].name(), "alias");
    assert_eq!(fields[0].value(), &string("late"));
    assert_eq!(
        fields[1].value(),
        &string("late"),
        "the sibling's persisted slot must mirror the shared state"
    );
    assert_eq!(
        fields[2].value(),
        &string("updated literal"),
        "unbound fields keep their literal behavior"
    );

    let persisted = session.persisted_state();
    let edited =
        session.apply_edit("search = Input(\"search\", \"Search edited\", \"search fallback\")\n");
    assert_eq!(edited.revision, 3);
    let fields = session.snapshot().field_values();
    assert_eq!(
        fields[0].value(),
        &string("late"),
        "the changed field's persisted slot must mirror the shared state"
    );
    assert_eq!(fields[1].value(), &string("late"));

    let (reopened, reopen_outcome) = runtime.ready(
        "root = Stack([search, alias, note, Text(\"You typed: \" + $query)])\nsearch = Input(\"search\", \"Search\", \"x\")\nalias = Input(\"alias\", \"Alias\", \"y\")\nnote = Input(\"note\", \"Note\", \"z\")\n$query = \"default\"\n",
        persisted,
    );
    assert_eq!(reopen_outcome.revision, 0);
    let fields = reopened.snapshot().field_values();
    assert_eq!(fields[0].value(), &string("late"));
    assert_eq!(fields[1].value(), &string("late"));
    assert_eq!(fields[2].value(), &string("z"));
}

#[test]
fn explicit_field_write_clears_pristine_even_when_value_matches_default() {
    let runtime = reference_runtime();
    let source = "$q = \"\"\nroot = Stack([search])\nsearch = Input(\"search\", \"S\", $q)\n";
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    let path = session.snapshot().field_values()[0].instance_path().clone();

    let unchanged = session.dispatch(crabui::Command::FieldChange {
        target: path.clone(),
        value: string(""),
    });
    assert_eq!(unchanged.revision, 1);

    let replaced = session.replace_source(
        "$q = \"changed\"\nroot = Stack([search])\nsearch = Input(\"search\", \"S\", $q)\n",
    );
    assert_eq!(replaced.revision, 2);
    assert_eq!(
        session.snapshot().state().get("$q"),
        Some(&string("")),
        "same-value explicit write must clear pristine and survive new defaults"
    );
    assert_eq!(session.snapshot().field_values()[0].value(), &string(""));
}

#[test]
fn field_change_persists_non_bound_fields_and_reopen_restores_them() {
    let runtime = reference_runtime();
    let source =
        "root = Stack([note, label])\nnote = Input(\"note\", \"Note\")\nlabel = Text(\"Static\")\n";
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    let field = &session.snapshot().field_values()[0];
    assert_eq!(field.instance_path().as_str(), "root.children[0]");
    assert_eq!(field.name(), "note");
    assert_eq!(field.component_type(), "input");
    assert_eq!(field.value(), &Value::Null);
    let path = field.instance_path().clone();

    let changed = session.dispatch(crabui::Command::FieldChange {
        target: path,
        value: string("rush"),
    });
    assert_eq!(changed.revision, 1);
    assert_eq!(
        session.snapshot().field_values()[0].value(),
        &string("rush")
    );

    let replaced = session.replace_source(
        "root = Stack([note, label])\nnote = Input(\"note\", \"Updated\")\nlabel = Text(\"Static\")\n",
    );
    assert_eq!(replaced.revision, 2);
    assert_eq!(
        session.snapshot().field_values()[0].value(),
        &string("rush")
    );

    let edited = session.apply_edit("label = Text(\"Changed\")\n");
    assert_eq!(edited.revision, 3);
    assert_eq!(
        session.snapshot().field_values()[0].value(),
        &string("rush")
    );
    assert_eq!(
        tree_text_at(
            session.snapshot().evaluated_tree().root().expect("root"),
            "root.children[1]",
        ),
        Some(string("Changed"))
    );

    let persisted = session.persisted_state();
    let json = serde_json::to_string(&persisted).expect("serialize persisted state");
    let restored: PersistedMessageState =
        serde_json::from_str(&json).expect("deserialize persisted state");
    assert_eq!(restored, persisted);

    let (reopened, outcome) = runtime.ready(
        "root = Stack([note, label])\nnote = Input(\"note\", \"Reopened\")\nlabel = Text(\"Static\")\n",
        restored,
    );
    assert_eq!(outcome.revision, 0);
    let fields = reopened.snapshot().field_values();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].value(), &string("rush"));
    assert_eq!(fields[0].component_type(), "input");
}

#[test]
fn persisted_state_excludes_diagnostics_and_round_trips_bound_state_and_fields() {
    let runtime = reference_runtime();
    let source = "$query = \"\"\nroot = Stack([search, Missing()])\nsearch = Input(\"search\", \"Search\", $query)\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "unknown-component")
    );
    let path = session.snapshot().field_values()[0].instance_path().clone();
    let changed = session.dispatch(crabui::Command::FieldChange {
        target: path,
        value: string("typed"),
    });
    assert_eq!(changed.revision, 1);

    let persisted = session.persisted_state();
    let json = serde_json::to_string(&persisted).expect("serialize persisted state");
    assert!(
        !json.contains("unknown-component"),
        "diagnostics must not persist: {json}"
    );
    let restored: PersistedMessageState =
        serde_json::from_str(&json).expect("deserialize persisted state");
    assert_eq!(restored, persisted);

    let (reopened, reopen_outcome) = runtime.ready(
        "$query = \"changed\"\nroot = Stack([search, Missing()])\nsearch = Input(\"search\", \"Search\", $query)\n",
        restored,
    );
    assert_eq!(reopen_outcome.revision, 0);
    assert_eq!(
        reopened.snapshot().state().get("$query"),
        Some(&string("typed")),
        "reopened user state is non-pristine and beats the changed default"
    );
    assert_eq!(
        reopened.snapshot().field_values()[0].value(),
        &string("typed")
    );
}

#[test]
fn unknown_non_field_and_malformed_field_change_targets_are_noops() {
    let runtime = reference_runtime();
    let source = "$query = \"\"\nroot = Stack([search, label])\nsearch = Input(\"search\", \"Search\", $query)\nlabel = Text(\"Static\")\n";
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    let before = session.snapshot().clone();

    for target in [
        target("missing.field"),
        target("root.children[1]"),
        target("root"),
    ] {
        let outcome = session.dispatch(crabui::Command::FieldChange {
            target,
            value: string("ignored"),
        });
        assert_eq!(outcome.mode, RuntimeMode::Ready);
        assert_eq!(outcome.revision, 0);
        assert!(outcome.effects.is_empty());
        assert!(outcome.events.is_empty());
        assert_eq!(outcome.diagnostics.len(), 1);
        assert_eq!(
            outcome.diagnostics[0].source(),
            crabui::DiagnosticSource::Runtime
        );
        assert_eq!(outcome.diagnostics[0].code(), "runtime-error");
        assert_eq!(session.snapshot(), &before);
    }

    let malformed_library = load_validated_library();
    let mut config = RuntimeConfig::default();
    config.profile = crabui::RuntimeProfile::new().with_field(crabui::FieldComponentProfile::new(
        "Text", "variant", "text", "text",
    ));
    let malformed_runtime = Runtime::new(malformed_library, config).expect("valid runtime");
    let (mut malformed, _) =
        malformed_runtime.ready("root = Text(\"hello\")\n", PersistedMessageState::default());
    let before = malformed.snapshot().clone();
    assert!(malformed.snapshot().field_values().is_empty());
    let outcome = malformed.dispatch(crabui::Command::FieldChange {
        target: target("root"),
        value: string("ignored"),
    });
    assert_eq!(outcome.revision, 0);
    assert_eq!(outcome.diagnostics.len(), 1);
    assert_eq!(outcome.diagnostics[0].code(), "runtime-error");
    assert_eq!(malformed.snapshot(), &before);
}

#[test]
fn streaming_pending_partial_state_references_do_not_leak_into_ready_state() {
    let runtime = reference_runtime();
    let source = "$name = \"Ada\"\n$note = \"\"\nroot = Stack([field, Text($name)])\nfield = Input(\"name\", \"Name\", $name)\n";
    let cut = source.find("$name)]").expect("cut point") + "$n".len();
    let (mut streaming, _) = runtime.streaming();
    let preview = streaming.push_source(&source[..cut]);
    assert_eq!(preview.mode, RuntimeMode::Streaming);
    assert!(preview.effects.is_empty());
    assert!(preview.events.is_empty());
    let finished = streaming.push_source(&source[cut..]);
    assert_eq!(finished.mode, RuntimeMode::Streaming);
    let ready = streaming.finish_source();
    assert_eq!(ready.mode, RuntimeMode::Ready);

    let (batch, _) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(
        streaming.snapshot().state(),
        batch.snapshot().state(),
        "partial pending identifiers must not leave stale state keys"
    );
    assert_eq!(
        streaming.snapshot().evaluated_tree(),
        batch.snapshot().evaluated_tree()
    );
    assert!(
        streaming.snapshot().state().get("$n").is_none(),
        "the partial `$n` identifier must not survive finish"
    );
}

#[test]
fn streaming_defaults_replace_pristine_values_until_user_writes_them() {
    let runtime = reference_runtime();
    let (mut session, _) = runtime.streaming();
    let first = session.push_source("$name = \"Al");
    assert_eq!(first.mode, RuntimeMode::Streaming);
    assert_eq!(session.snapshot().state().get("$name"), Some(&string("Al")));

    let second = session.push_source(
        "ice\"\nroot = Stack([field, Text($name)])\nfield = Input(\"field\", \"F\", $name)\n",
    );
    assert_eq!(second.revision, 2);
    assert_eq!(
        session.snapshot().state().get("$name"),
        Some(&string("Alice")),
        "a completed pristine default replaces the truncated default"
    );

    let finished = session.finish_source();
    assert_eq!(finished.mode, RuntimeMode::Ready);
    assert_eq!(finished.revision, 3);
    assert_eq!(
        session.snapshot().state().get("$name"),
        Some(&string("Alice"))
    );
    assert_eq!(
        session.snapshot().field_values()[0].value(),
        &string("Alice")
    );
}
