//! Public-API tests for the Mutation lifecycle and suspended action plans.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    Command, HostEffect, HostEventKind, InstancePath, MutationState, Object, PersistedMessageState,
    Runtime, RuntimeConfig, RuntimeMode, RuntimeProfile, ToolCatalog, ToolError, ToolKind,
    ToolOutcome, Value,
};

fn runtime_with_tools(tools: &[&str]) -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(tools.iter().copied());
    Runtime::new(load_validated_library(), config).expect("valid runtime")
}

fn reference_runtime() -> Runtime {
    runtime_with_tools(&[])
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

fn object(entries: Vec<(&str, Value)>) -> Object {
    let mut object = Object::with_capacity(entries.len());
    for (key, value) in entries {
        object.insert(key, value);
    }
    object
}

fn tool_calls(outcome: &crabui::RuntimeOutcome) -> Vec<&crabui::ToolRequest> {
    outcome
        .effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::ToolCall(request) => Some(request),
            HostEffect::Refresh(_) => None,
        })
        .collect()
}

fn text_at(session: &crabui::Session, path: &str) -> Option<Value> {
    fn walk(node: &crabui::Node, path: &str) -> Option<Value> {
        match node {
            crabui::Node::Component(component) => {
                if component.path().as_str() == path {
                    return match component.prop("text") {
                        Some(crabui::Node::Value(value)) => Some(value.clone()),
                        _ => None,
                    };
                }
                component
                    .props()
                    .iter()
                    .find_map(|prop| walk(prop.value(), path))
            }
            crabui::Node::Array(items) => items.iter().find_map(|item| walk(item, path)),
            crabui::Node::Object(entries) => {
                entries.iter().find_map(|(_, value)| walk(value, path))
            }
            _ => None,
        }
    }
    session
        .snapshot()
        .evaluated_tree()
        .root()
        .and_then(|root| walk(root, path))
}

const MUTATION_SOURCE: &str = r#"$title = "Bug"
root = Stack([create, statusText])
create = Button("Create", Action([@Run(newTicket), @ToAssistant("Created")]))
statusText = Text(newTicket.status)
newTicket = Mutation("createTicket", {title: $title})
"#;

#[test]
fn mutation_starts_idle_and_run_emits_tool_call_loading_and_suspends() {
    let runtime = runtime_with_tools(&["createTicket"]);
    let (mut session, open) = runtime.ready(MUTATION_SOURCE, PersistedMessageState::default());
    assert_eq!(open.mode, RuntimeMode::Ready);
    assert_eq!(open.revision, 0);
    assert!(open.effects.is_empty(), "mutations never run on open");
    assert!(open.events.is_empty());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.name(), "newTicket");
    assert_eq!(status.statement_id(), "newTicket");
    assert_eq!(status.status(), MutationState::Idle);
    assert!(status.is_idle());
    assert_eq!(status.data(), &Value::Null);
    assert_eq!(status.error(), None);
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("idle")));

    let ran = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(ran.mode, RuntimeMode::Ready);
    assert_eq!(ran.revision, 1);
    assert!(
        ran.events.is_empty(),
        "steps after @Run(mutation) stay suspended: {:?}",
        ran.events
    );
    assert!(ran.diagnostics.is_empty(), "{:?}", ran.diagnostics);
    let calls = tool_calls(&ran);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "createTicket");
    assert_eq!(calls[0].kind(), ToolKind::Mutation);
    assert_eq!(calls[0].arguments().get("title"), Some(&string("Bug")));
    assert_eq!(calls[0].arguments().len(), 1);

    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Loading);
    assert!(status.is_loading());
    assert_eq!(status.tool(), Some("createTicket"));
    assert_eq!(status.data(), &Value::Null);
    assert_eq!(status.error(), None);
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("loading"))
    );
}

#[test]
fn success_resolution_updates_result_and_resumes_remaining_steps_in_order() {
    let runtime = runtime_with_tools(&["createTicket", "fetchStats"]);
    let source = r#"$note = "before"
root = Stack([contact, statusText])
contact = Form("contact", [noteField, send])
noteField = Input("note", "Note", $note)
send = Button("Send", Action([@Run(newTicket), @Set($note, "first"), @ToAssistant("one"), @Set($note, "second"), @ToAssistant("two"), @Run(stats)]))
statusText = Text(newTicket.status + ":" + (newTicket.error == null ? "clear" : "error"))
newTicket = Mutation("createTicket", {title: "Bug"})
stats = Query("fetchStats", {}, {count: 0})
"#;
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("idle:clear")));

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0].children[1]"),
    });
    assert_eq!(triggered.revision, 1);
    assert!(triggered.events.is_empty());
    let calls = tool_calls(&triggered);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "createTicket");
    let request_id = calls[0].request_id();

    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("id", number(7.0))]))),
    });
    assert_eq!(resolved.mode, RuntimeMode::Ready);
    assert_eq!(resolved.revision, 2);
    assert!(resolved.diagnostics.is_empty(), "{:?}", resolved.diagnostics);

    let calls = tool_calls(&resolved);
    assert_eq!(
        calls.len(),
        1,
        "resumed query effect only; original mutation call is not re-emitted"
    );
    assert_eq!(calls[0].tool(), "fetchStats");
    assert_eq!(calls[0].kind(), ToolKind::Query);
    assert_eq!(resolved.events.len(), 2);
    let first = &resolved.events[0];
    assert_eq!(
        first.kind(),
        &HostEventKind::ContinueConversation {
            message: "one".to_owned(),
            context: None,
        }
    );
    assert_eq!(first.form_name(), Some("contact"));
    let form_state = first.form_state();
    assert_eq!(form_state.get("$note"), None);
    let note_entry = match form_state.get("note") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected form field entry, got {other:?}"),
    };
    assert_eq!(note_entry.get("value"), Some(&string("first")));
    assert_eq!(note_entry.get("componentType"), Some(&string("input")));

    let second = &resolved.events[1];
    assert_eq!(
        second.kind(),
        &HostEventKind::ContinueConversation {
            message: "two".to_owned(),
            context: None,
        }
    );
    assert_eq!(second.form_name(), Some("contact"));
    let note_entry = match second.form_state().get("note") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected form field entry, got {other:?}"),
    };
    assert_eq!(note_entry.get("value"), Some(&string("second")));

    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Success);
    assert!(status.is_success());
    assert_eq!(
        status.data(),
        &Value::Object(object(vec![("id", number(7.0))]))
    );
    assert_eq!(status.error(), None);
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("success:clear"))
    );
    assert_eq!(session.snapshot().state().get("$note"), Some(&string("second")));
    let note_field = session
        .snapshot()
        .field_values()
        .into_iter()
        .find(|field| field.name() == "note")
        .expect("note field");
    assert_eq!(note_field.value(), &string("second"));
    assert_eq!(
        session
            .snapshot()
            .query_status("stats")
            .expect("stats status")
            .loading(),
        true
    );
}
