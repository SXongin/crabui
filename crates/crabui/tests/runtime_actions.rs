//! Public-API tests for runtime action plans, state actions, and host events.

#[allow(dead_code)]
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{load_library_text, load_validated_library};
use crabui::{
    Command, CustomFunctionError, CustomFunctions, HostEventKind, InstancePath, LibrarySpec,
    Limits, PersistedMessageState, Runtime, RuntimeConfig, RuntimeMode, RuntimeProfile,
    ValidatedLibrary, Value,
};

fn reference_runtime() -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    Runtime::new(load_validated_library(), config).expect("valid runtime")
}

fn target(path: &str) -> InstancePath {
    path.parse().expect("valid instance path")
}

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn number(value: f64) -> Value {
    Value::Number(crabui::Number::new(value).expect("finite"))
}

#[test]
fn trigger_action_runs_set_reset_and_assistant_event_in_order() {
    let runtime = reference_runtime();
    let source = "$n = 1\n$m = 7\nroot = Stack([bump, go, Text($n + \":\" + $m)])\nbump = Button(\"Bump\", Action([@Set($m, 9)]))\ngo = Button(\"Go\", Action([@Set($n, 5), @Reset($m), @ToAssistant(\"done\")]))\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let bumped = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(bumped.mode, RuntimeMode::Ready);
    assert_eq!(bumped.revision, 1);
    assert!(bumped.effects.is_empty());
    assert!(bumped.events.is_empty());
    assert!(bumped.diagnostics.is_empty(), "{:?}", bumped.diagnostics);
    assert_eq!(session.snapshot().state().get("$m"), Some(&number(9.0)));
    assert_eq!(session.snapshot().state().get("$n"), Some(&number(1.0)));

    let went = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(went.mode, RuntimeMode::Ready);
    assert_eq!(went.revision, 2);
    assert!(went.effects.is_empty());
    assert!(went.diagnostics.is_empty(), "{:?}", went.diagnostics);
    assert_eq!(went.events.len(), 1);
    let event = &went.events[0];
    assert_eq!(
        event.kind(),
        &HostEventKind::ContinueConversation {
            message: "done".to_owned(),
            context: None,
        }
    );
    assert_eq!(event.form_name(), None);
    assert_eq!(event.form_state().get("$n"), Some(&number(5.0)));
    assert_eq!(event.form_state().get("$m"), Some(&number(7.0)));
    assert_eq!(event.form_state().len(), 2);
    assert_eq!(session.snapshot().state().get("$n"), Some(&number(5.0)));
    assert_eq!(session.snapshot().state().get("$m"), Some(&number(7.0)));
    let root = session
        .snapshot()
        .evaluated_tree()
        .root()
        .expect("re-rendered root");
    let rendered_text = match root {
        crabui::Node::Component(stack) => match &stack.children()[2] {
            crabui::Node::Component(text) => text.prop("text"),
            other => panic!("expected Text child, got {other:?}"),
        },
        other => panic!("expected Stack root, got {other:?}"),
    };
    assert_eq!(
        rendered_text,
        Some(&crabui::Node::Value(string("5:7"))),
        "final snapshot must reflect plan state changes"
    );
}

#[test]
fn set_value_expressions_evaluate_when_steps_run_and_reset_restores_defaults() {
    let runtime = reference_runtime();
    let source = "$a = 1\n$b = 10\n$m = 7\nroot = Stack([go, Text($a + \":\" + $b + \":\" + $m)])\ngo = Button(\"Go\", Action([@Set($a, 5), @Set($b, $a + 1), @Set($m, 99), @Reset($m), @Reset($ghost), @ToAssistant(\"first\"), @Set($a, 8), @ToAssistant(\"second\")]))\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.revision, 1);
    assert!(outcome.effects.is_empty());
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
    assert_eq!(outcome.events.len(), 2);

    let first = &outcome.events[0];
    assert_eq!(
        first.kind(),
        &HostEventKind::ContinueConversation {
            message: "first".to_owned(),
            context: None,
        }
    );
    assert_eq!(first.form_state().get("$a"), Some(&number(5.0)));
    assert_eq!(first.form_state().get("$b"), Some(&number(6.0)));
    assert_eq!(first.form_state().get("$m"), Some(&number(7.0)));
    assert_eq!(first.form_state().get("$ghost"), Some(&Value::Null));

    let second = &outcome.events[1];
    assert_eq!(
        second.kind(),
        &HostEventKind::ContinueConversation {
            message: "second".to_owned(),
            context: None,
        }
    );
    assert_eq!(second.form_state().get("$a"), Some(&number(8.0)));
    assert_eq!(second.form_state().get("$b"), Some(&number(6.0)));
    assert_eq!(second.form_state().get("$m"), Some(&number(7.0)));

    assert_eq!(session.snapshot().state().get("$a"), Some(&number(8.0)));
    assert_eq!(session.snapshot().state().get("$b"), Some(&number(6.0)));
    assert_eq!(session.snapshot().state().get("$m"), Some(&number(7.0)));
    assert_eq!(session.snapshot().state().get("$ghost"), Some(&Value::Null));
}

#[test]
fn set_and_reset_clear_pristine_even_when_values_match_defaults() {
    let runtime = reference_runtime();
    let source = "$m = 7\nroot = Stack([reset, set])\nreset = Button(\"Reset\", @Reset($m))\nset = Button(\"Set\", @Set($m, 7))\n";
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    let reset = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(reset.revision, 1);
    assert!(reset.diagnostics.is_empty());

    let replaced = session.replace_source(
        "$m = 99\nroot = Stack([reset, set])\nreset = Button(\"Reset\", @Reset($m))\nset = Button(\"Set\", @Set($m, 7))\n",
    );
    assert_eq!(replaced.revision, 2);
    assert_eq!(
        session.snapshot().state().get("$m"),
        Some(&number(7.0)),
        "explicit @Reset must clear pristine and survive a changed default"
    );

    let set = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(set.revision, 3);
    let replaced_again = session.replace_source(
        "$m = 100\nroot = Stack([reset, set])\nreset = Button(\"Reset\", @Reset($m))\nset = Button(\"Set\", @Set($m, 7))\n",
    );
    assert_eq!(replaced_again.revision, 4);
    assert_eq!(
        session.snapshot().state().get("$m"),
        Some(&number(7.0)),
        "explicit @Set must clear pristine even when writing the default value"
    );
}

#[test]
fn fixed_action_arguments_evaluate_at_render_while_set_expressions_use_current_state() {
    let runtime = reference_runtime();
    let source = "$msg = \"start\"\nroot = Stack([send])\nsend = Button(\"Send\", Action([@Set($msg, \"changed\"), @ToAssistant($msg)]))\n";
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.revision, 1);
    assert_eq!(outcome.events.len(), 1);
    assert_eq!(
        outcome.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "start".to_owned(),
            context: None,
        }
    );
    assert_eq!(
        outcome.events[0].form_state().get("$msg"),
        Some(&string("changed"))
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

fn notify_runtime() -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    Runtime::new(library_with_notify_action(), config).expect("valid runtime")
}

fn params(entries: Vec<(&str, Value)>) -> crabui::Object {
    let mut object = crabui::Object::with_capacity(entries.len());
    for (key, value) in entries {
        object.insert(key, value);
    }
    object
}

fn object_value(entries: Vec<(&str, Value)>) -> Value {
    Value::Object(params(entries))
}

#[test]
fn to_assistant_context_open_url_and_custom_action_events_match_declared_shapes() {
    let runtime = notify_runtime();
    let source = r#"root = Stack([withContext, zero, noContext, absent, docs, copy, both, omit, extra])
withContext = Button("Context", @ToAssistant("Save order", {orderId: 42, tags: ["rush"]}))
zero = Button("Zero", @ToAssistant("Pick zero", 0))
noContext = Button("NoContext", @ToAssistant("Plain", null))
absent = Button("Absent", @ToAssistant("Only"))
docs = Button("Docs", @OpenUrl("https://openui.com"))
copy = Button("Copy", @CopyToClipboard("hello"))
both = Button("Both", Action([@Notify("a b"), @ToAssistant("Copied")]))
omit = Button("Omit", @Notify("hi"))
extra = Button("Extra", @Notify("hi", null, "n", "ignored"))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let trigger = |session: &mut crabui::Session, index: usize| {
        session.dispatch(Command::TriggerAction {
            component: target(&format!("root.children[{index}]")),
        })
    };

    let context = trigger(&mut session, 0);
    assert_eq!(context.revision, 1);
    assert_eq!(
        context.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "Save order".to_owned(),
            context: Some(object_value(vec![
                ("orderId", number(42.0)),
                ("tags", Value::Array(vec![string("rush")])),
            ])),
        }
    );

    let zero = trigger(&mut session, 1);
    assert_eq!(
        zero.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "Pick zero".to_owned(),
            context: Some(number(0.0)),
        }
    );

    for index in [2usize, 3] {
        let outcome = trigger(&mut session, index);
        let HostEventKind::ContinueConversation { context, .. } = outcome.events[0].kind() else {
            panic!("expected continue_conversation");
        };
        assert_eq!(context, &None);
    }

    let docs = trigger(&mut session, 4);
    assert_eq!(docs.events.len(), 1);
    assert_eq!(
        docs.events[0].kind(),
        &HostEventKind::OpenUrl {
            url: "https://openui.com".to_owned(),
        }
    );

    let copy = trigger(&mut session, 5);
    assert_eq!(
        copy.events[0].kind(),
        &HostEventKind::CustomAction {
            name: "CopyToClipboard".to_owned(),
            params: params(vec![("text", string("hello"))]),
        }
    );

    let both = trigger(&mut session, 6);
    assert_eq!(both.events.len(), 2);
    assert_eq!(
        both.events[0].kind(),
        &HostEventKind::CustomAction {
            name: "Notify".to_owned(),
            params: params(vec![("message", string("a b")), ("level", string("info")),]),
        }
    );
    assert_eq!(
        both.events[1].kind(),
        &HostEventKind::ContinueConversation {
            message: "Copied".to_owned(),
            context: None,
        }
    );

    let omit = trigger(&mut session, 7);
    assert_eq!(
        omit.events[0].kind(),
        &HostEventKind::CustomAction {
            name: "Notify".to_owned(),
            params: params(vec![("message", string("hi")), ("level", string("info")),]),
        }
    );

    let extra = trigger(&mut session, 8);
    assert_eq!(
        extra.events[0].kind(),
        &HostEventKind::CustomAction {
            name: "Notify".to_owned(),
            params: params(vec![
                ("message", string("hi")),
                ("level", string("info")),
                ("note", string("n")),
            ]),
        }
    );
}

#[test]
fn invalid_custom_action_runtime_arguments_suppress_events_and_report_runtime_error() {
    let runtime = notify_runtime();
    let source = "$level = \"info\"\nroot = Stack([search, notify])\nsearch = Input(\"level\", \"Level\", $level)\nnotify = Button(\"Notify\", @Notify(\"hi\", $level))\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let valid = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(valid.events.len(), 1);
    assert_eq!(
        valid.events[0].kind(),
        &HostEventKind::CustomAction {
            name: "Notify".to_owned(),
            params: params(vec![("message", string("hi")), ("level", string("info")),]),
        }
    );

    let changed = session.dispatch(Command::FieldChange {
        target: target("root.children[0]"),
        value: string("bogus"),
    });
    assert_eq!(changed.revision, 2);
    assert!(
        changed.diagnostics.iter().any(|diagnostic| {
            diagnostic.source() == crabui::DiagnosticSource::Runtime
                && diagnostic.code() == "runtime-error"
        }),
        "invalid runtime custom action argument must report runtime-error: {:?}",
        changed.diagnostics
    );

    let before = session.snapshot().clone();
    let suppressed = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(suppressed.revision, 2);
    assert!(suppressed.events.is_empty());
    assert!(suppressed.effects.is_empty());
    assert_eq!(suppressed.diagnostics.len(), 1);
    assert_eq!(
        suppressed.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(suppressed.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &before);
}

#[test]
fn nested_lone_reference_and_plain_list_action_forms_behave_per_spec() {
    let runtime = reference_runtime();
    let source = r#"$n = 1
$saved = false
$mode = "docs"
root = Stack([nested, lone, go, ask, plain])
nested = Button("Nested", Action([@Set($n, 2), Action([@Set($n, $n + 3), @ToAssistant("nested done")])]))
lone = Button("Lone", @Set($n, 9))
docsStep = @OpenUrl("https://openui.com")
go = Button("Go", docsStep)
ask = Button("Ask", $mode == "docs" ? @ToAssistant("Docs please") : null)
plain = Button("Plain", [@Set($saved, true), @ToAssistant("Saved")])
"#;
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());

    let nested = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(nested.revision, 1);
    assert_eq!(nested.events.len(), 1);
    assert_eq!(
        nested.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "nested done".to_owned(),
            context: None,
        }
    );
    assert_eq!(nested.events[0].form_state().get("$n"), Some(&number(5.0)));
    assert_eq!(session.snapshot().state().get("$n"), Some(&number(5.0)));

    let lone = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(lone.revision, 2);
    assert_eq!(session.snapshot().state().get("$n"), Some(&number(9.0)));

    let go = session.dispatch(Command::TriggerAction {
        component: target("root.children[2]"),
    });
    assert_eq!(go.revision, 3);
    assert_eq!(
        go.events[0].kind(),
        &HostEventKind::OpenUrl {
            url: "https://openui.com".to_owned(),
        }
    );

    let ask = session.dispatch(Command::TriggerAction {
        component: target("root.children[3]"),
    });
    assert_eq!(ask.revision, 4);
    assert_eq!(
        ask.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "Docs please".to_owned(),
            context: None,
        }
    );

    let before = session.snapshot().clone();
    let plain = session.dispatch(Command::TriggerAction {
        component: target("root.children[4]"),
    });
    assert_eq!(plain.revision, 4);
    assert!(plain.events.is_empty());
    assert!(plain.effects.is_empty());
    assert_eq!(plain.diagnostics.len(), 1);
    assert_eq!(plain.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &before);
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&Value::Bool(false)),
        "plain action list must remain data and never run"
    );
}

#[test]
fn each_template_actions_capture_their_element_values() {
    let runtime = reference_runtime();
    let source = "$picked = \"\"\n$items = [{id: \"a\"}, {id: \"b\"}]\nroot = Stack(@Each($items, \"item\", Button(\"Pick \" + item.id, @Set($picked, item.id))))\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let first = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(first.revision, 1);
    assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$picked"),
        Some(&string("a"))
    );

    let second = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(second.revision, 2);
    assert!(second.diagnostics.is_empty(), "{:?}", second.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$picked"),
        Some(&string("b"))
    );
}

#[test]
fn invalid_and_unresolved_action_steps_become_noops_while_later_steps_run() {
    let runtime = reference_runtime();
    let source = "$x = 0\nroot = Stack([go])\ngo = Button(\"Go\", Action([@NoSuch(), @Set($x, 1), @ToAssistant(\"after\")]))\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "unknown-function"),
        "{:?}",
        open.diagnostics
    );
    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.revision, 1);
    assert_eq!(outcome.events.len(), 1);
    assert_eq!(outcome.events[0].form_state().get("$x"), Some(&number(1.0)));
    assert_eq!(
        outcome.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "after".to_owned(),
            context: None,
        }
    );
}

#[test]
fn missing_run_target_stops_plan_with_runtime_error_and_no_later_steps() {
    let runtime = reference_runtime();
    let source = "$note = \"kept\"\nroot = Stack([go])\ngo = Button(\"Go\", Action([@Run(ghost), @ToAssistant(\"after\"), @Set($note, \"changed\")]))\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.mode, RuntimeMode::Ready);
    assert_eq!(outcome.revision, 1);
    assert!(outcome.effects.is_empty(), "{:?}", outcome.effects);
    assert!(outcome.events.is_empty(), "{:?}", outcome.events);
    assert_eq!(outcome.diagnostics.len(), 1, "{:?}", outcome.diagnostics);
    let diagnostic = &outcome.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Runtime);
    assert_eq!(diagnostic.code(), "runtime-error");
    assert_eq!(diagnostic.statement_id(), Some("ghost"));
    assert_eq!(diagnostic.message(), "unknown run target \"ghost\"");
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("kept"))
    );
}

#[test]
fn non_query_run_value_target_stops_plan_with_runtime_error_and_no_later_steps() {
    let runtime = reference_runtime();
    let source = "$note = \"kept\"\nroot = Stack([go])\nhelper = $note\ngo = Button(\"Go\", Action([@Run(helper), @ToAssistant(\"after\"), @Set($note, \"changed\")]))\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.mode, RuntimeMode::Ready);
    assert_eq!(outcome.revision, 1);
    assert!(outcome.effects.is_empty(), "{:?}", outcome.effects);
    assert!(outcome.events.is_empty(), "{:?}", outcome.events);
    assert_eq!(outcome.diagnostics.len(), 1, "{:?}", outcome.diagnostics);
    let diagnostic = &outcome.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Runtime);
    assert_eq!(diagnostic.code(), "runtime-error");
    assert_eq!(diagnostic.statement_id(), Some("helper"));
    assert_eq!(diagnostic.message(), "unknown run target \"helper\"");
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("kept"))
    );
}

#[test]
fn trigger_action_unknown_and_non_action_targets_are_diagnostic_noops() {
    let runtime = reference_runtime();
    let source = "$x = 0\nroot = Stack([button, label, plain, list])\nbutton = Button(\"Go\", @Set($x, 1))\nlabel = Text(\"hello\")\nplain = Button(\"Plain\")\nlist = Button(\"List\", [@Set($x, 1), @ToAssistant(\"never\")])\n";
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    let before = session.snapshot().clone();
    for path in [
        "missing",
        "root",
        "root.children[1]",
        "root.children[2]",
        "root.children[3]",
    ] {
        let outcome = session.dispatch(Command::TriggerAction {
            component: target(path),
        });
        assert_eq!(outcome.mode, RuntimeMode::Ready);
        assert_eq!(outcome.revision, 0, "{path}");
        assert!(outcome.effects.is_empty(), "{path}");
        assert!(outcome.events.is_empty(), "{path}");
        assert_eq!(outcome.diagnostics.len(), 1, "{path}");
        assert_eq!(
            outcome.diagnostics[0].source(),
            crabui::DiagnosticSource::Runtime
        );
        assert_eq!(outcome.diagnostics[0].code(), "runtime-error");
        assert_eq!(session.snapshot(), &before);
    }
}

#[test]
fn page_level_events_project_state_and_fields_with_profile_component_types() {
    let library = load_validated_library();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::new()
        .with_form_component("Form", "name")
        .with_field_component("Input", "name", "value", "text-box")
        .with_trigger_action("Button", "action");
    let runtime = Runtime::new(library, config).expect("valid runtime");
    let source = "$note = \"old\"\nroot = Stack([field, send])\nfield = Input(\"note\", \"Note\", $note)\nsend = Button(\"Send\", Action([@ToAssistant(\"Send\")]))\n";
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());

    let changed = session.dispatch(Command::FieldChange {
        target: target("root.children[0]"),
        value: string("rush"),
    });
    assert_eq!(changed.revision, 1);

    let sent = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(sent.revision, 2);
    assert_eq!(sent.events.len(), 1);
    let event = &sent.events[0];
    assert_eq!(event.form_name(), None);
    assert_eq!(event.form_state().get("$note"), Some(&string("rush")));
    let field_entry = match event.form_state().get("note") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected page field entry, got {other:?}"),
    };
    assert_eq!(
        field_entry.keys().collect::<Vec<_>>(),
        ["value", "componentType"]
    );
    assert_eq!(field_entry.get("value"), Some(&string("rush")));
    assert_eq!(field_entry.get("componentType"), Some(&string("text-box")));

    let repeated = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(repeated.revision, 3);
    assert_eq!(
        repeated.events.len(),
        1,
        "outcomes never duplicate earlier events"
    );
}

#[test]
fn set_value_expressions_resolve_derived_statements_with_updated_state() {
    let runtime = reference_runtime();
    let source = r#"$a = 1
doubled = $a * 2
root = Stack([go])
go = Button("Go", Action([@Set($a, 5), @Set($out, doubled)]))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.revision, 1);
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
    assert_eq!(session.snapshot().state().get("$out"), Some(&number(10.0)));
}

#[test]
fn unresolved_action_steps_become_noops_while_later_steps_run() {
    let runtime = reference_runtime();
    let source = r#"$x = 0
root = Stack([arrayGo, wrappedGo, nestedGo, lone, conditional])
arrayGo = Button("Array", Action([@Set($x, missing), @ToAssistant("array after")]))
wrappedGo = Button("Wrapped", Action(@Set($x, missing), @ToAssistant("wrapped after")))
nestedGo = Button("Nested", Action(Action(@Set($x, missing), @ToAssistant("inner")), @ToAssistant("outer")))
lone = Button("Lone", @Set($x, missing))
conditional = Button("Conditional", missing ? @ToAssistant("yes") : @ToAssistant("no"))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let array = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(array.revision, 1);
    assert_eq!(array.events.len(), 1);
    assert_eq!(
        array.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "array after".to_owned(),
            context: None,
        }
    );
    assert_eq!(array.events[0].form_state().get("$x"), Some(&number(0.0)));

    let wrapped = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(wrapped.revision, 2);
    assert_eq!(wrapped.events.len(), 1);
    assert_eq!(
        wrapped.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "wrapped after".to_owned(),
            context: None,
        }
    );
    assert_eq!(
        session.snapshot().state().get("$x"),
        Some(&number(0.0)),
        "unresolved @Set must not run"
    );

    let nested = session.dispatch(Command::TriggerAction {
        component: target("root.children[2]"),
    });
    assert_eq!(nested.revision, 3);
    assert_eq!(nested.events.len(), 2);
    assert_eq!(
        nested.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "inner".to_owned(),
            context: None,
        }
    );
    assert_eq!(
        nested.events[1].kind(),
        &HostEventKind::ContinueConversation {
            message: "outer".to_owned(),
            context: None,
        }
    );

    let lone = session.dispatch(Command::TriggerAction {
        component: target("root.children[3]"),
    });
    assert_eq!(lone.revision, 4);
    assert!(lone.events.is_empty());
    assert!(lone.diagnostics.is_empty(), "{:?}", lone.diagnostics);
    assert_eq!(session.snapshot().state().get("$x"), Some(&number(0.0)));

    let conditional = session.dispatch(Command::TriggerAction {
        component: target("root.children[4]"),
    });
    assert_eq!(conditional.revision, 5);
    assert!(conditional.events.is_empty());
    assert!(
        conditional.diagnostics.is_empty(),
        "{:?}",
        conditional.diagnostics
    );
    assert_eq!(session.snapshot().state().get("$x"), Some(&number(0.0)));
}

#[test]
fn post_action_render_evaluation_step_overflow_aborts_atomically_and_recovers() {
    let expensive =
        "@Count(@Filter([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20], \"\", \">\", 0))";
    let source = format!(
        "$flag = false\nroot = Stack([go, Text($flag ? {expensive} : \"cheap\")])\ngo = Button(\"Go\", Action([@Set($flag, true), @ToAssistant(\"after\")]))\n"
    );
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.limits = crabui::Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "initial cheap branch must evaluate within the limit: {:?}",
        open.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false))
    );
    let persisted_before = session.persisted_state();

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert!(triggered.effects.is_empty(), "{:?}", triggered.effects);
    assert!(
        triggered.events.is_empty(),
        "failed post-action render must not emit accumulated events: {:?}",
        triggered.events
    );
    assert!(
        triggered
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        triggered.diagnostics
    );
    assert!(
        session.snapshot().evaluated_tree().is_empty(),
        "failed render must not leave a partial tree"
    );
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false)),
        "aborted action must not commit its state write"
    );
    assert_eq!(session.persisted_state(), persisted_before);

    let recovered = session.apply_edit("root = Stack([Text(\"recovered\")])\n");
    assert_eq!(recovered.revision, 2);
    assert!(
        recovered
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        recovered.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().root().is_some());
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false))
    );
}

#[test]
fn combined_deferred_set_step_evaluation_limit_aborts_action_atomically_and_recovers() {
    let expensive = "@Count(@Filter([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], \"\", \">\", 0)) + 1";
    let many_steps = (0..6)
        .map(|_| format!("@Set($v, $flag ? {expensive} : 0)"))
        .collect::<Vec<_>>()
        .join(", ");
    let source = format!(
        "$flag = false\n$v = 0\n$probe = 0\nroot = Stack([single, many, Text($v + \"\")])\nsingle = Button(\"One\", Action([@Set($flag, true), @Set($probe, $flag ? {expensive} : 0), @Set($flag, false)]))\nmany = Button(\"Many\", Action([@Set($flag, true), {many_steps}, @Set($flag, false), @ToAssistant(\"after\")]))\n"
    );
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.limits = crabui::Limits::default().with_max_eval_steps(120);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "initial render must evaluate within the limit: {:?}",
        open.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false))
    );
    assert_eq!(session.snapshot().state().get("$v"), Some(&number(0.0)));

    // One expensive step fits inside the shared revision budget; the combined
    // deferred @Set work must not reset that budget per step.
    let single = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(single.revision, 1);
    assert!(single.effects.is_empty(), "{:?}", single.effects);
    assert!(single.events.is_empty(), "{:?}", single.events);
    assert!(
        single
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        single.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$probe"),
        Some(&number(11.0))
    );
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false))
    );
    let snapshot_before = session.snapshot().clone();
    let persisted_before = session.persisted_state();

    let many = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(many.revision, 1);
    assert!(many.effects.is_empty(), "{:?}", many.effects);
    assert!(many.events.is_empty(), "{:?}", many.events);
    assert!(
        many.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        many.diagnostics
    );
    assert_eq!(session.snapshot(), &snapshot_before);
    assert_eq!(session.persisted_state(), persisted_before);
    assert_eq!(
        session.snapshot().state().get("$v"),
        Some(&number(0.0)),
        "aborted multi-step action must not commit partial state writes"
    );
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false)),
        "aborted multi-step action must not commit its opening flag write"
    );

    let recovered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(recovered.revision, 2);
    assert!(recovered.effects.is_empty(), "{:?}", recovered.effects);
    assert!(recovered.events.is_empty(), "{:?}", recovered.events);
    assert!(
        recovered
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        recovered.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$probe"),
        Some(&number(11.0))
    );
    assert_eq!(session.snapshot().state().get("$v"), Some(&number(0.0)));
}

#[test]
fn ready_open_defers_expensive_set_value_until_trigger_and_aborts_atomically() {
    let expensive =
        "@Count(@Filter([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20], \"\", \">\", 0))";
    let source = format!(
        "$out = 0\nroot = Stack([go, Text($out + \"\")])\ngo = Button(\"Go\", @Set($out, {expensive}))\n"
    );
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "opening Ready must not evaluate @Set value expressions: {:?}",
        open.diagnostics
    );
    assert!(
        session.snapshot().evaluated_tree().root().is_some(),
        "Ready open must render a tree even when the deferred @Set value is expensive"
    );
    assert_eq!(session.snapshot().state().get("$out"), Some(&number(0.0)));
    let snapshot_before = session.snapshot().clone();
    let persisted_before = session.persisted_state();

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.mode, RuntimeMode::Ready);
    assert_eq!(triggered.revision, 0);
    assert!(triggered.effects.is_empty(), "{:?}", triggered.effects);
    assert!(triggered.events.is_empty(), "{:?}", triggered.events);
    assert!(
        triggered
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "triggering the expensive @Set must hit limit-exceeded: {:?}",
        triggered.diagnostics
    );
    assert_eq!(session.snapshot(), &snapshot_before);
    assert_eq!(session.persisted_state(), persisted_before);
    assert_eq!(
        session.snapshot().state().get("$out"),
        Some(&number(0.0)),
        "aborted @Set must not commit its state write"
    );
}

#[test]
fn set_value_custom_function_is_deferred_from_ready_open_until_step_runs() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let mut functions = CustomFunctions::new();
    functions.insert("Upper", move |args: &[Value]| match args {
        [Value::String(text)] => {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(Value::String(text.to_uppercase()))
        }
        _ => Err(CustomFunctionError::new("Upper expects one string")),
    });
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.custom_functions = functions;
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let source = "$out = \"\"\nroot = Stack([go, Text($out + \"\")])\ngo = Button(\"Go\", @Set($out, @Upper(\"ok\")))\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    assert!(session.snapshot().evaluated_tree().root().is_some());
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "render and plan compilation must not invoke custom functions in @Set values"
    );

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    assert_eq!(triggered.mode, RuntimeMode::Ready);
    assert!(
        triggered.diagnostics.is_empty(),
        "{:?}",
        triggered.diagnostics
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "triggering the step must evaluate the deferred @Set value expression"
    );
    assert_eq!(session.snapshot().state().get("$out"), Some(&string("OK")));
}
