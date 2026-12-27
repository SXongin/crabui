//! Public-API tests for the Mutation lifecycle and suspended action plans.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    Command, CustomFunctionError, CustomFunctions, HostEffect, HostEventKind, InstancePath, Limits,
    MutationState, Object, PersistedMessageState, Runtime, RuntimeConfig, RuntimeMode,
    RuntimeProfile, ToolCatalog, ToolError, ToolKind, ToolOutcome, Value,
};

fn runtime_with_tools(tools: &[&str]) -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(tools.iter().copied());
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

fn expensive_expression() -> String {
    format!(
        "@Count(@Filter([{}], \"\", \">\", 0))",
        (1..=64)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",")
    )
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
statusText = Text(newTicket.status + ":" + (newTicket.data == null ? "null" : "set") + ":" + (newTicket.error == null ? "null" : "set"))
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
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("idle:null:null"))
    );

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
        Some(string("loading:null:null"))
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
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("idle:clear"))
    );
    let initial_query_request = tool_calls(&open)[0].request_id();

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0].children[1]"),
    });
    assert_eq!(triggered.revision, 1);
    assert!(triggered.events.is_empty());
    let calls = tool_calls(&triggered);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "createTicket");
    let request_id = calls[0].request_id();
    assert_ne!(
        request_id, initial_query_request,
        "query and mutation tool calls share one unique request id space"
    );

    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("id", number(7.0))]))),
    });
    assert_eq!(resolved.mode, RuntimeMode::Ready);
    assert_eq!(resolved.revision, 2);
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );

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
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("second"))
    );
    let note_field = session
        .snapshot()
        .field_values()
        .iter()
        .find(|field| field.name() == "note")
        .expect("note field");
    assert_eq!(note_field.value(), &string("second"));
    assert!(
        session
            .snapshot()
            .query_status("stats")
            .expect("stats status")
            .loading()
    );
}

#[test]
fn failure_resolution_marks_error_emits_diagnostic_and_stops_remaining_steps() {
    let runtime = runtime_with_tools(&["createTicket", "fetchStats"]);
    let source = r#"$note = "before"
root = Stack([send, statusText, noteField])
send = Button("Send", Action([@Run(newTicket), @Set($note, "after"), @ToAssistant("never"), @Run(stats)]))
statusText = Text(newTicket.status + ":" + (newTicket.error == null ? "clear" : newTicket.error.code))
noteField = Input("note", "Note", $note)
newTicket = Mutation("createTicket", {title: "Bug"})
stats = Query("fetchStats", {}, {count: 0})
"#;
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("idle:clear"))
    );

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    let calls = tool_calls(&triggered);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "createTicket");
    let request_id = calls[0].request_id();

    let failed = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Error(ToolError {
            code: Some("mcp-error".to_owned()),
            message: "upstream down".to_owned(),
        }),
    });
    assert_eq!(failed.mode, RuntimeMode::Ready);
    assert_eq!(failed.revision, 2);
    assert!(failed.effects.is_empty(), "{:?}", failed.effects);
    assert!(failed.events.is_empty(), "{:?}", failed.events);
    assert_eq!(failed.diagnostics.len(), 1, "{:?}", failed.diagnostics);
    let diagnostic = &failed.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Mutation);
    assert_eq!(diagnostic.code(), "mcp-error");
    assert_eq!(diagnostic.statement_id(), Some("newTicket"));
    assert_eq!(diagnostic.tool_name(), Some("createTicket"));
    assert_eq!(diagnostic.message(), "upstream down");

    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Error);
    assert!(status.is_error());
    assert_eq!(status.data(), &Value::Null);
    let error = status.error().expect("structured mutation error");
    assert_eq!(error.code(), "mcp-error");
    assert_eq!(error.message(), "upstream down");
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("error:mcp-error"))
    );
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("before"))
    );
    assert_eq!(
        session
            .snapshot()
            .field_values()
            .iter()
            .find(|field| field.name() == "note")
            .expect("note field")
            .value(),
        &string("before"),
        "steps after the failed mutation must not run"
    );
    assert!(session.snapshot().diagnostics().contains(diagnostic));

    let triggered_again = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered_again.revision, 3);
    let calls = tool_calls(&triggered_again);
    assert_eq!(calls.len(), 1);
    let retry_request_id = calls[0].request_id();
    assert_ne!(retry_request_id, request_id);
    let failed_again = session.dispatch(Command::ResolveTool {
        request_id: retry_request_id,
        outcome: ToolOutcome::Error(ToolError::new("plain failure")),
    });
    assert_eq!(failed_again.revision, 4);
    assert!(failed_again.effects.is_empty());
    assert!(failed_again.events.is_empty());
    assert_eq!(failed_again.diagnostics.len(), 1);
    let diagnostic = &failed_again.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Mutation);
    assert_eq!(diagnostic.code(), "tool-error");
    assert_eq!(diagnostic.statement_id(), Some("newTicket"));
    assert_eq!(diagnostic.tool_name(), Some("createTicket"));
    assert_eq!(diagnostic.message(), "plain failure");
    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Error);
    assert_eq!(status.error().expect("error").code(), "tool-error");
    assert_eq!(status.error().expect("error").message(), "plain failure");
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("error:tool-error"))
    );

    let triggered_success = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered_success.revision, 5);
    let success_request_id = tool_calls(&triggered_success)[0].request_id();
    let recovered = session.dispatch(Command::ResolveTool {
        request_id: success_request_id,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(recovered.revision, 6);
    assert!(
        recovered.diagnostics.is_empty(),
        "{:?}",
        recovered.diagnostics
    );
    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Success);
    assert_eq!(status.data(), &Value::Null);
    assert_eq!(status.error(), None);
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("success:clear"))
    );
}

#[test]
fn missing_mutation_tool_fails_immediately_with_catalog_hint_and_error_result() {
    let runtime = runtime_with_tools(&["Search", "CreateTicket", "listTickets"]);
    let source = r#"$title = "Bug"
root = Stack([create, statusText])
create = Button("Create", Action([@ToAssistant("before"), @Run(newTicket), @ToAssistant("after")]))
statusText = Text(newTicket.status + ":" + (newTicket.error == null ? "clear" : newTicket.error.code))
newTicket = Mutation("createTicket", {title: $title})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    assert!(open.effects.is_empty());
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("idle:clear"))
    );

    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.revision, 1);
    assert!(
        tool_calls(&outcome).is_empty(),
        "missing tool emits no ToolCall"
    );
    assert!(outcome.effects.is_empty());
    assert_eq!(outcome.events.len(), 1, "only the step before the run ran");
    assert_eq!(
        outcome.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "before".to_owned(),
            context: None,
        }
    );
    assert_eq!(outcome.diagnostics.len(), 1, "{:?}", outcome.diagnostics);
    let diagnostic = &outcome.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Mutation);
    assert_eq!(diagnostic.code(), "tool-not-found");
    assert_eq!(diagnostic.statement_id(), Some("newTicket"));
    assert_eq!(diagnostic.tool_name(), Some("createTicket"));
    let hint = diagnostic.hint().expect("catalog hint");
    let search = hint.find("Search").expect("Search in hint");
    let create_ticket = hint.find("CreateTicket").expect("CreateTicket in hint");
    let list_tickets = hint.find("listTickets").expect("listTickets in hint");
    assert!(
        search < create_ticket && create_ticket < list_tickets,
        "hint must preserve ordered catalog and case: {hint}"
    );

    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Error);
    assert_eq!(status.tool(), Some("createTicket"));
    assert_eq!(status.data(), &Value::Null);
    let error = status.error().expect("structured mutation error");
    assert_eq!(error.code(), "tool-not-found");
    assert_eq!(error.message(), diagnostic.message());
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("error:tool-not-found"))
    );
    assert_eq!(
        session.snapshot().state().get("$title"),
        Some(&string("Bug"))
    );
    assert!(session.snapshot().diagnostics().contains(diagnostic));
}

#[test]
fn missing_mutation_tool_fails_fast_before_expensive_arguments_under_limit() {
    let expensive = expensive_expression();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["Search", "listTickets"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let source = format!(
        r#"root = Stack([create, statusText])
create = Button("Create", Action([@Run(newTicket)]))
statusText = Text(newTicket.status + ":" + (newTicket.error == null ? "clear" : newTicket.error.code))
newTicket = Mutation("createTicket", {{ n: {expensive} }})
"#
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    assert!(open.effects.is_empty(), "{:?}", open.effects);
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("idle:clear"))
    );

    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.mode, RuntimeMode::Ready);
    assert_eq!(outcome.revision, 1);
    assert!(tool_calls(&outcome).is_empty());
    assert!(outcome.effects.is_empty(), "{:?}", outcome.effects);
    assert!(outcome.events.is_empty(), "{:?}", outcome.events);
    assert!(
        outcome
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        outcome.diagnostics
    );
    assert_eq!(outcome.diagnostics.len(), 1, "{:?}", outcome.diagnostics);
    let diagnostic = &outcome.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Mutation);
    assert_eq!(diagnostic.code(), "tool-not-found");
    assert_eq!(diagnostic.statement_id(), Some("newTicket"));
    assert_eq!(diagnostic.tool_name(), Some("createTicket"));
    let hint = diagnostic.hint().expect("catalog hint");
    let search = hint.find("Search").expect("Search in hint");
    let list = hint.find("listTickets").expect("listTickets in hint");
    assert!(search < list, "hint must keep catalog order: {hint}");

    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Error);
    assert_eq!(status.tool(), Some("createTicket"));
    assert_eq!(status.data(), &Value::Null);
    let error = status.error().expect("structured mutation error");
    assert_eq!(error.code(), "tool-not-found");
    assert_eq!(error.message(), diagnostic.message());
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("error:tool-not-found"))
    );
}

#[test]
fn mutation_tool_expression_step_overflow_still_aborts_with_limit_exceeded() {
    let expensive = expensive_expression();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["save"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let source = format!(
        r#"root = Stack([create, statusText])
create = Button("Create", Action([@Run(newTicket)]))
statusText = Text(newTicket.status)
newTicket = Mutation({expensive}, {{}})
"#
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let before = session.snapshot().clone();
    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.revision, 0, "{:?}", outcome.diagnostics);
    assert!(outcome.effects.is_empty(), "{:?}", outcome.effects);
    assert!(outcome.events.is_empty(), "{:?}", outcome.events);
    assert!(
        outcome
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        outcome.diagnostics
    );
    assert!(
        outcome.diagnostics.iter().all(|diagnostic| {
            diagnostic.code() != "tool-not-found" && diagnostic.code() != "runtime-error"
        }),
        "{:?}",
        outcome.diagnostics
    );
    assert_eq!(session.snapshot(), &before);
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("status")
            .status(),
        MutationState::Idle
    );
}

#[test]
fn invalid_mutation_tool_fails_before_expensive_arguments() {
    let expensive = expensive_expression();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["save"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let source = format!(
        r#"root = Stack([create, statusText])
create = Button("Create", Action([@Run(newTicket)]))
statusText = Text(newTicket.status + ":" + (newTicket.error == null ? "clear" : newTicket.error.code))
newTicket = Mutation(5, {{ n: {expensive} }})
"#
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.revision, 1);
    assert!(tool_calls(&outcome).is_empty());
    assert!(outcome.effects.is_empty(), "{:?}", outcome.effects);
    assert!(
        outcome
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        outcome.diagnostics
    );
    let diagnostic = outcome
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "runtime-error")
        .expect("runtime-error diagnostic");
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Mutation);
    assert_eq!(diagnostic.statement_id(), Some("newTicket"));
    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Error);
    assert_eq!(status.tool(), None);
    assert_eq!(status.error().expect("error").code(), "runtime-error");
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("error:runtime-error"))
    );
}

#[test]
fn mutation_argument_expression_diagnostic_is_propagated_with_tool_request_once() {
    let runtime = runtime_with_tools(&["lookup"]);
    let source = r#"root = Stack([run, statusText])
run = Button("Run", Action([@Run(save)]))
statusText = Text(save.status)
save = Mutation("lookup", {filter: @NoSuchFunction()})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    assert!(open.effects.is_empty(), "{:?}", open.effects);

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    let diagnostics: Vec<_> = triggered
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code() == "unknown-function")
        .collect();
    assert_eq!(diagnostics.len(), 1, "{:?}", triggered.diagnostics);
    assert_eq!(diagnostics[0].statement_id(), Some("save"));
    assert_eq!(session.snapshot().diagnostics(), &triggered.diagnostics);
    let calls = tool_calls(&triggered);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "lookup");
    assert_eq!(calls[0].kind(), ToolKind::Mutation);
    assert_eq!(calls[0].arguments().len(), 1);
    assert_eq!(calls[0].arguments().get("filter"), Some(&Value::Null));
    let request_id = calls[0].request_id();
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("status")
            .status(),
        MutationState::Loading
    );

    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(resolved.revision, 2);
    assert!(
        resolved.diagnostics.is_empty(),
        "unchanged diagnostics must not repeat in the outcome: {:?}",
        resolved.diagnostics
    );
    assert_eq!(session.snapshot().diagnostics(), &triggered.diagnostics);
    assert_eq!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code() == "unknown-function")
            .count(),
        1
    );
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("status")
            .status(),
        MutationState::Success
    );

    let persisted = session.persisted_state();
    let (mut reopened, reopened_open) = runtime.ready(source, persisted);
    assert!(
        reopened_open.diagnostics.is_empty(),
        "{:?}",
        reopened_open.diagnostics
    );
    assert!(reopened.snapshot().diagnostics().is_empty());
    let rerun = reopened.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(
        rerun
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code() == "unknown-function")
            .count(),
        1,
        "{:?}",
        rerun.diagnostics
    );
    let calls = tool_calls(&rerun);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].arguments().get("filter"), Some(&Value::Null));
}

#[test]
fn mutation_failure_resolution_preserves_argument_diagnostics_and_clears_on_rerun() {
    let runtime = runtime_with_tools(&["lookup"]);
    let source = r#"root = Stack([run, statusText])
run = Button("Run", Action([@Run(save)]))
statusText = Text(save.status + ":" + (save.data == null ? "null" : "set") + ":" + (save.error == null ? "clear" : save.error.code))
save = Mutation("lookup", {filter: @NoSuchFunction()})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    let calls = tool_calls(&triggered);
    assert_eq!(calls.len(), 1);
    let request_id = calls[0].request_id();
    assert_eq!(
        triggered.diagnostics.len(),
        1,
        "{:?}",
        triggered.diagnostics
    );
    assert_eq!(triggered.diagnostics[0].code(), "unknown-function");
    assert_eq!(triggered.diagnostics[0].statement_id(), Some("save"));
    assert_eq!(session.snapshot().diagnostics(), &triggered.diagnostics);

    let failed = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Error(ToolError::new("lookup failed")),
    });
    assert_eq!(failed.revision, 2);
    assert_eq!(failed.diagnostics.len(), 1, "{:?}", failed.diagnostics);
    assert_eq!(failed.diagnostics[0].code(), "tool-error");
    assert_eq!(failed.diagnostics[0].statement_id(), Some("save"));
    assert_eq!(failed.diagnostics[0].tool_name(), Some("lookup"));
    assert_eq!(failed.diagnostics[0].message(), "lookup failed");
    let snapshot_diagnostics = session.snapshot().diagnostics();
    let codes: Vec<_> = snapshot_diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code())
        .collect();
    assert_eq!(codes, ["unknown-function", "tool-error"]);
    assert_eq!(
        snapshot_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code() == "unknown-function")
            .count(),
        1
    );
    assert_eq!(
        snapshot_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code() == "tool-error")
            .count(),
        1
    );
    let status = session
        .snapshot()
        .mutation_status("save")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Error);
    assert_eq!(status.data(), &Value::Null);
    let error = status.error().expect("structured error");
    assert_eq!(error.code(), "tool-error");
    assert_eq!(error.message(), "lookup failed");
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("error:null:tool-error"))
    );

    let rerun = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(rerun.revision, 3);
    let calls = tool_calls(&rerun);
    assert_eq!(calls.len(), 1);
    let retry_request_id = calls[0].request_id();
    assert_ne!(retry_request_id, request_id);
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("mutation status")
            .status(),
        MutationState::Loading
    );
    assert_eq!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code() == "unknown-function")
            .count(),
        1
    );

    let resolved = session.dispatch(Command::ResolveTool {
        request_id: retry_request_id,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(resolved.revision, 4);
    assert!(
        resolved.diagnostics.is_empty(),
        "unchanged diagnostics must not repeat in the outcome: {:?}",
        resolved.diagnostics
    );
    let snapshot_diagnostics = session.snapshot().diagnostics();
    assert_eq!(snapshot_diagnostics.len(), 1, "{:?}", snapshot_diagnostics);
    assert_eq!(snapshot_diagnostics[0].code(), "unknown-function");
    assert_eq!(snapshot_diagnostics[0].statement_id(), Some("save"));
    let status = session
        .snapshot()
        .mutation_status("save")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Success);
    assert_eq!(status.data(), &Value::Null);
    assert_eq!(status.error(), None);
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("success:null:clear"))
    );
}

#[test]
fn resumed_plan_mutation_argument_diagnostic_is_propagated_once() {
    let runtime = runtime_with_tools(&["lookup"]);
    let source = r#"root = Stack([run, statusText])
run = Button("Run", Action([@Run(first), @Run(second)]))
statusText = Text(first.status + ":" + second.status)
first = Mutation("lookup", {})
second = Mutation("lookup", {filter: @NoSuchFunction()})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let started = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert!(started.diagnostics.is_empty(), "{:?}", started.diagnostics);
    let calls = tool_calls(&started);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "lookup");
    let first_request = calls[0].request_id();

    let resumed = session.dispatch(Command::ResolveTool {
        request_id: first_request,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(resumed.revision, 2);
    assert_eq!(resumed.diagnostics.len(), 1, "{:?}", resumed.diagnostics);
    assert_eq!(resumed.diagnostics[0].code(), "unknown-function");
    assert_eq!(resumed.diagnostics[0].statement_id(), Some("second"));
    assert_eq!(session.snapshot().diagnostics(), &resumed.diagnostics);
    let calls = tool_calls(&resumed);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "lookup");
    assert_eq!(calls[0].arguments().get("filter"), Some(&Value::Null));
    let second_request = calls[0].request_id();

    let resolved = session.dispatch(Command::ResolveTool {
        request_id: second_request,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(resolved.revision, 3);
    assert!(
        resolved.diagnostics.is_empty(),
        "unchanged diagnostics must not repeat: {:?}",
        resolved.diagnostics
    );
    assert_eq!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code() == "unknown-function")
            .count(),
        1
    );
}

#[test]
fn missing_mutation_tool_without_prior_step_stops_before_later_event_and_recovers() {
    let runtime = runtime_with_tools(&["Search", "CreateTicket", "listTickets"]);
    let source = r#"$title = "Bug"
root = Stack([create, statusText])
create = Button("Create", Action([@Run(newTicket), @ToAssistant("after")]))
statusText = Text(newTicket.status + ":" + (newTicket.error == null ? "clear" : newTicket.error.code))
newTicket = Mutation("createTicket", {title: $title})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    assert!(open.effects.is_empty());
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("idle:clear"))
    );

    let outcome = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(outcome.mode, RuntimeMode::Ready);
    assert_eq!(outcome.revision, 1);
    assert!(
        tool_calls(&outcome).is_empty(),
        "missing tool emits no ToolCall"
    );
    assert!(outcome.effects.is_empty(), "{:?}", outcome.effects);
    assert!(
        outcome.events.is_empty(),
        "later @ToAssistant step must not run: {:?}",
        outcome.events
    );
    assert_eq!(outcome.diagnostics.len(), 1, "{:?}", outcome.diagnostics);
    let diagnostic = &outcome.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Mutation);
    assert_eq!(diagnostic.code(), "tool-not-found");
    assert_eq!(diagnostic.statement_id(), Some("newTicket"));
    assert_eq!(diagnostic.tool_name(), Some("createTicket"));
    assert!(diagnostic.hint().is_some(), "catalog hint is preserved");
    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Error);
    assert_eq!(status.tool(), Some("createTicket"));
    assert_eq!(status.data(), &Value::Null);
    assert_eq!(
        status.error().expect("structured error").code(),
        "tool-not-found"
    );
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("error:tool-not-found"))
    );
    assert!(session.snapshot().diagnostics().contains(diagnostic));

    // No suspended plan was left behind: the failed action can run again and
    // the session remains fully usable.
    let repeated = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(repeated.revision, 2);
    assert!(tool_calls(&repeated).is_empty());
    assert!(repeated.events.is_empty());
    assert_eq!(repeated.diagnostics.len(), 1);

    let recovered = session.replace_source("root = Stack([Text(\"recovered\")])\n");
    assert_eq!(
        recovered.revision, 3,
        "replace_source must not be rejected by a stale suspended plan: {:?}",
        recovered.diagnostics
    );
    assert_eq!(
        text_at(&session, "root.children[0]"),
        Some(string("recovered"))
    );
}

#[test]
fn suspended_plan_rejects_interactions_and_source_changes_but_accepts_resolve_tool() {
    let runtime = runtime_with_tools(&["createTicket"]);
    let source = r#"$note = "before"
$other = "x"
root = Stack([contact, pageField, otherButton, statusText])
contact = Form("contact", [noteField, send])
noteField = Input("note", "Note", $note)
send = Button("Send", Action([@Run(newTicket), @ToAssistant("after")]))
pageField = Input("other", "Other", $other)
otherButton = Button("Other", Action([@ToAssistant("other run")]))
statusText = Text(newTicket.status)
newTicket = Mutation("createTicket", {title: $note})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0].children[1]"),
    });
    assert_eq!(triggered.revision, 1);
    let calls = tool_calls(&triggered);
    assert_eq!(calls.len(), 1);
    let request_id = calls[0].request_id();
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("status")
            .status(),
        MutationState::Loading
    );

    let before = session.snapshot().clone();
    let rejected = vec![
        Command::FieldChange {
            target: target("root.children[1]"),
            value: string("changed"),
        },
        Command::TriggerAction {
            component: target("root.children[0].children[1]"),
        },
        Command::TriggerAction {
            component: target("root.children[2]"),
        },
        Command::SubmitForm {
            form: target("root.children[0]"),
            patch: object(vec![("note", string("submitted"))]),
        },
    ];
    for command in rejected {
        let label = format!("{command:?}");
        let outcome = session.dispatch(command);
        assert_eq!(outcome.revision, 1, "{label}");
        assert!(outcome.effects.is_empty(), "{label}");
        assert!(
            tool_calls(&outcome).is_empty(),
            "second run must emit no new tool call: {label}"
        );
        assert!(outcome.events.is_empty(), "{label}");
        assert_eq!(outcome.diagnostics.len(), 1, "{label}");
        assert_eq!(
            outcome.diagnostics[0].source(),
            crabui::DiagnosticSource::Runtime,
            "{label}"
        );
        assert_eq!(outcome.diagnostics[0].code(), "runtime-error", "{label}");
        assert_eq!(session.snapshot(), &before, "{label}");
    }

    let source_before = session.source().to_owned();
    let replaced = session.replace_source("root = Stack([Text(\"replaced\")])\n");
    assert_eq!(replaced.revision, 1);
    assert!(replaced.effects.is_empty());
    assert!(replaced.events.is_empty());
    assert_eq!(replaced.diagnostics.len(), 1);
    assert_eq!(
        replaced.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(replaced.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &before);
    assert_eq!(session.source(), source_before);

    let edited = session.apply_edit("root = Stack([Text(\"edited\")])\n");
    assert_eq!(edited.revision, 1);
    assert!(edited.effects.is_empty());
    assert!(edited.events.is_empty());
    assert_eq!(edited.diagnostics.len(), 1);
    assert_eq!(
        edited.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(edited.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &before);
    assert_eq!(session.source(), source_before);

    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(resolved.revision, 2);
    assert!(resolved.effects.is_empty(), "{:?}", resolved.effects);
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );
    assert_eq!(resolved.events.len(), 1);
    assert_eq!(
        resolved.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "after".to_owned(),
            context: None,
        }
    );
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("status")
            .status(),
        MutationState::Success
    );
}

#[test]
fn unknown_and_resolved_mutation_requests_are_noops_and_reopen_starts_idle() {
    let runtime = runtime_with_tools(&["createTicket"]);
    let source = r#"$title = "Bug"
root = Stack([create, statusText])
create = Button("Create", Action([@Run(newTicket)]))
statusText = Text(newTicket.status)
newTicket = Mutation("createTicket", {title: $title})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.effects.is_empty());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    let request_id = tool_calls(&triggered)[0].request_id();
    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("id", number(7.0))]))),
    });
    assert_eq!(resolved.revision, 2);
    assert!(resolved.events.is_empty());
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("status")
            .data(),
        &Value::Object(object(vec![("id", number(7.0))]))
    );

    let before = session.snapshot().clone();
    for stale_id in [request_id, crabui::RequestId::new(999)] {
        let outcome = session.dispatch(Command::ResolveTool {
            request_id: stale_id,
            outcome: ToolOutcome::Success(Value::Object(object(vec![("id", number(8.0))]))),
        });
        assert_eq!(outcome.revision, 2);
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

    let persisted = session.persisted_state();
    let (reopened, reopened_open) = runtime.ready(source, persisted);
    assert_eq!(reopened_open.revision, 0);
    assert!(
        reopened_open.effects.is_empty(),
        "reopened mutations start idle"
    );
    assert!(reopened_open.events.is_empty());
    assert!(reopened_open.diagnostics.is_empty());
    let status = reopened
        .snapshot()
        .mutation_status("newTicket")
        .expect("mutation status");
    assert_eq!(status.status(), MutationState::Idle);
    assert_eq!(status.data(), &Value::Null);
    assert_eq!(status.error(), None);
    assert_eq!(text_at(&reopened, "root.children[1]"), Some(string("idle")));
    assert_eq!(
        reopened.snapshot().state().get("$title"),
        Some(&string("Bug"))
    );
}

#[test]
fn mutation_run_evaluates_arguments_against_current_state() {
    let runtime = runtime_with_tools(&["createTicket"]);
    let source = r#"$title = "old"
root = Stack([send])
send = Button("Send", Action([@Set($title, "new"), @Run(newTicket)]))
newTicket = Mutation("createTicket", {title: $title})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.effects.is_empty());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    let calls = tool_calls(&triggered);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].arguments().get("title"), Some(&string("new")));
    assert_eq!(
        session.snapshot().state().get("$title"),
        Some(&string("new"))
    );
}

#[test]
fn resolving_a_query_while_mutation_suspended_is_accepted() {
    let runtime = runtime_with_tools(&["createTicket", "fetchStats"]);
    let source = r#"$title = "Bug"
root = Stack([create, statsText])
create = Button("Create", Action([@Run(newTicket), @ToAssistant("Created")]))
statsText = Text(stats.count + "")
newTicket = Mutation("createTicket", {title: $title})
stats = Query("fetchStats", {}, {count: 0})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let query_request = tool_calls(&open)[0].request_id();
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("0")));

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    let mutation_request = tool_calls(&triggered)[0].request_id();
    assert_ne!(mutation_request, query_request);

    let query_resolved = session.dispatch(Command::ResolveTool {
        request_id: query_request,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("count", number(3.0))]))),
    });
    assert_eq!(query_resolved.revision, 2);
    assert!(
        query_resolved.diagnostics.is_empty(),
        "{:?}",
        query_resolved.diagnostics
    );
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("3")));
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("status")
            .status(),
        MutationState::Loading
    );

    let mutation_resolved = session.dispatch(Command::ResolveTool {
        request_id: mutation_request,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(mutation_resolved.revision, 3);
    assert!(
        mutation_resolved.diagnostics.is_empty(),
        "{:?}",
        mutation_resolved.diagnostics
    );
    assert_eq!(mutation_resolved.events.len(), 1);
    assert_eq!(
        mutation_resolved.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "Created".to_owned(),
            context: None,
        }
    );
}

#[test]
fn source_updates_preserve_surviving_mutations_and_reset_changed_or_removed_ones() {
    let runtime = runtime_with_tools(&["createTicket"]);
    let source = r#"$title = "Bug"
root = Stack([create, statusText])
create = Button("Create", Action([@Run(newTicket)]))
statusText = Text(newTicket.status)
newTicket = Mutation("createTicket", {title: $title})
"#;
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    let request_id = tool_calls(&triggered)[0].request_id();
    session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("id", number(7.0))]))),
    });
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("status")
            .status(),
        MutationState::Success
    );

    // Unchanged surviving mutation keeps its status while the surrounding
    // program changes.
    let unchanged = session.replace_source(
        "$title = \"Bug\"\nroot = Stack([create, statusText])\ncreate = Button(\"Create\", Action([@Run(newTicket)]))\nstatusText = Text(newTicket.status)\nnewTicket = Mutation(\"createTicket\", {title: $title})\n",
    );
    assert_eq!(unchanged.revision, 3);
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("status")
            .status(),
        MutationState::Success
    );
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("success"))
    );

    // Changing the mutation definition returns it to idle, and the rendered
    // tree reflects the reset immediately.
    let changed = session.replace_source(
        "$title = \"Bug\"\nroot = Stack([create, statusText])\ncreate = Button(\"Create\", Action([@Run(newTicket)]))\nstatusText = Text(newTicket.status)\nnewTicket = Mutation(\"createTicket\", {title: $title, extra: 1})\n",
    );
    assert_eq!(changed.revision, 4);
    let status = session
        .snapshot()
        .mutation_status("newTicket")
        .expect("status");
    assert_eq!(status.status(), MutationState::Idle);
    assert_eq!(status.data(), &Value::Null);
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("idle")));

    // Removing the mutation prunes its ephemeral state; re-adding it starts
    // idle again.
    let removed = session.replace_source("root = Stack([Text(\"gone\")])\n");
    assert_eq!(removed.revision, 5);
    assert!(session.snapshot().mutation_statuses().is_empty());
    let readded = session.replace_source(source);
    assert_eq!(readded.revision, 6);
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("status")
            .status(),
        MutationState::Idle
    );
}

#[test]
fn limit_abort_while_resuming_commits_success_and_clears_suspended_plan() {
    let expensive = format!(
        "@Count(@Filter([{}], \"\", \"==\", \"X\"))",
        vec!["@Upper(\"x\")"; 60].join(", ")
    );
    let source = format!(
        "$flag = false\n$note = \"\"\nroot = Stack([go, statusText])\ngo = Button(\"Go\", Action([@Run(save), @Set($flag, true), @ToAssistant(\"resumed\"), @Set($note, $flag ? {expensive} : \"cheap\"), @ToAssistant(\"after\")]))\nstatusText = Text(save.status + \":\" + $note)\nsave = Mutation(\"save\", {{}})\n"
    );
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["save"]);
    let mut functions = CustomFunctions::new();
    functions.insert("Upper", |args: &[Value]| match args {
        [Value::String(text)] => Ok(string(&text.to_uppercase())),
        _ => Err(CustomFunctionError::new("Upper expects one string")),
    });
    config.custom_functions = functions;
    config.limits = Limits::default().with_max_eval_steps(120);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    assert!(
        triggered.diagnostics.is_empty(),
        "{:?}",
        triggered.diagnostics
    );
    let request_id = tool_calls(&triggered)[0].request_id();
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("status")
            .status(),
        MutationState::Loading
    );

    let result = Value::Object(object(vec![("id", number(7.0))]));
    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(result.clone()),
    });
    assert_eq!(resolved.mode, RuntimeMode::Ready);
    assert_eq!(
        resolved.revision, 2,
        "limit abort must still commit the success resolution"
    );
    assert!(resolved.effects.is_empty(), "{:?}", resolved.effects);
    assert!(resolved.events.is_empty(), "{:?}", resolved.events);
    assert!(
        resolved
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        resolved.diagnostics
    );
    let status = session.snapshot().mutation_status("save").expect("status");
    assert_eq!(status.status(), MutationState::Success);
    assert_eq!(status.data(), &result);
    assert_eq!(status.error(), None);
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false)),
        "aborted resumed steps must not apply partial state"
    );
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("")),
        "aborted resumed steps must not apply partial state"
    );
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("success:"))
    );

    let before = session.snapshot().clone();
    let repeated = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("id", number(8.0))]))),
    });
    assert_eq!(repeated.revision, 2);
    assert!(repeated.effects.is_empty());
    assert!(repeated.events.is_empty());
    assert_eq!(repeated.diagnostics.len(), 1);
    assert_eq!(
        repeated.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(repeated.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &before);

    let recovered = session.replace_source(
        "root = Stack([go, statusText])\ngo = Button(\"Go\", Action([@Run(save)]))\nstatusText = Text(save.status)\nsave = Mutation(\"save\", {})\n",
    );
    assert_eq!(
        recovered.revision, 3,
        "replace_source must not be rejected by a stale suspended plan: {:?}",
        recovered.diagnostics
    );
    assert!(
        recovered
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        recovered.diagnostics
    );
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("status")
            .status(),
        MutationState::Success,
        "committed success must survive source recovery"
    );

    let retriggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(retriggered.revision, 4);
    let retry_calls = tool_calls(&retriggered);
    assert_eq!(retry_calls.len(), 1);
    assert_ne!(retry_calls[0].request_id(), request_id);
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("status")
            .status(),
        MutationState::Loading,
        "the recovered session can start a fresh mutation"
    );
}

#[test]
fn event_context_limit_abort_while_resuming_commits_success_without_partial_event() {
    let expensive = format!(
        "@Count(@Filter([{}], \"\", \"==\", \"X\"))",
        vec!["@Upper(\"x\")"; 60].join(", ")
    );
    let source = format!(
        "$flag = false\nroot = Stack([go, statusText])\ngo = Button(\"Go\", Action([@Run(save), @Set($flag, true), @ToAssistant(\"after\")]))\nstatusText = Text(save.status + \":\" + ($flag ? {expensive} : \"cheap\"))\nsave = Mutation(\"save\", {{}})\n"
    );
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["save"]);
    let mut functions = CustomFunctions::new();
    functions.insert("Upper", |args: &[Value]| match args {
        [Value::String(text)] => Ok(string(&text.to_uppercase())),
        _ => Err(CustomFunctionError::new("Upper expects one string")),
    });
    config.custom_functions = functions;
    config.limits = Limits::default().with_max_eval_steps(120);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    assert!(
        triggered.diagnostics.is_empty(),
        "{:?}",
        triggered.diagnostics
    );
    let request_id = tool_calls(&triggered)[0].request_id();
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("loading:cheap"))
    );

    let result = Value::Object(object(vec![("id", number(9.0))]));
    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(result.clone()),
    });
    assert_eq!(resolved.mode, RuntimeMode::Ready);
    assert_eq!(
        resolved.revision, 2,
        "event/render limit abort must still commit the success resolution"
    );
    assert!(resolved.effects.is_empty(), "{:?}", resolved.effects);
    assert!(
        resolved.events.is_empty(),
        "the @ToAssistant event must not be emitted: {:?}",
        resolved.events
    );
    assert!(
        resolved
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        resolved.diagnostics
    );
    let status = session.snapshot().mutation_status("save").expect("status");
    assert_eq!(status.status(), MutationState::Success);
    assert_eq!(status.data(), &result);
    assert_eq!(status.error(), None);
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false)),
        "aborted resumed @Set must not apply partial state"
    );
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("success:cheap"))
    );

    let before = session.snapshot().clone();
    let repeated = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(repeated.revision, 2);
    assert!(repeated.effects.is_empty());
    assert!(repeated.events.is_empty());
    assert_eq!(repeated.diagnostics.len(), 1);
    assert_eq!(repeated.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &before);
}

#[test]
fn query_limit_abort_while_suspended_via_refresh_clears_plan_and_recovers() {
    let expensive = format!(
        "@Count(@Filter([{}], \"\", \">\", 0))",
        (1..=20)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let source = format!(
        "$flag = false\nargs = {{ n: $flag ? {expensive} : 1 }}\nroot = Stack([go, statusText])\ngo = Button(\"Go\", Action([@Set($flag, true), @Run(save)]))\nstatusText = Text(save.status)\nsave = Mutation(\"save\", {{}})\nq = Query(\"get\", args, {{n: 0}})\n"
    );
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["save", "get"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    assert_eq!(tool_calls(&open).len(), 1);

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    assert!(
        triggered.diagnostics.is_empty(),
        "{:?}",
        triggered.diagnostics
    );
    assert_eq!(tool_calls(&triggered).len(), 1);
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("status")
            .status(),
        MutationState::Loading
    );
    let persisted_before = session.persisted_state();

    let refreshed = session.dispatch(Command::Refresh {
        query: "q".to_owned(),
    });
    assert_eq!(refreshed.revision, 2);
    assert!(refreshed.effects.is_empty(), "{:?}", refreshed.effects);
    assert!(refreshed.events.is_empty(), "{:?}", refreshed.events);
    assert!(
        refreshed
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        refreshed.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert!(session.snapshot().query_statuses().is_empty());
    assert!(session.snapshot().mutation_statuses().is_empty());
    assert_eq!(session.persisted_state(), persisted_before);

    let recovered = session.replace_source(
        "root = Stack([go, statusText])\ngo = Button(\"Go\", Action([@Run(save)]))\nstatusText = Text(save.status)\nsave = Mutation(\"save\", {})\n",
    );
    assert_eq!(
        recovered.revision, 3,
        "replace_source must not be rejected by a stale suspended plan: {:?}",
        recovered.diagnostics
    );
    assert!(
        recovered
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        recovered.diagnostics
    );
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("idle")));

    let retriggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(retriggered.revision, 4);
    assert_eq!(tool_calls(&retriggered).len(), 1);
}

#[test]
fn query_limit_abort_while_suspended_via_query_resolution_clears_plan_and_recovers() {
    let expensive = format!(
        "@Count(@Filter([{}], \"\", \">\", 0))",
        (1..=20)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let source = format!(
        "root = Stack([go, statusText])\ngo = Button(\"Go\", Action([@Run(save), @ToAssistant(\"after\")]))\nstatusText = Text(save.status)\nsave = Mutation(\"save\", {{}})\nq1 = Query(\"get\", {{}}, {{ n: 1 }})\nq2 = Query(\"get\", {{}}, {{ n: q1.n == 999 ? {expensive} : 0 }})\n"
    );
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["save", "get"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    assert!(
        open.diagnostics.is_empty(),
        "query defaults must stay under the limit until resolution: {:?}",
        open.diagnostics
    );
    let open_calls = tool_calls(&open);
    assert_eq!(open_calls.len(), 2);
    let query_request = open_calls[0].request_id();
    assert_eq!(open_calls[0].tool(), "get");
    assert_eq!(open_calls[1].tool(), "get");

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    assert!(
        triggered.diagnostics.is_empty(),
        "{:?}",
        triggered.diagnostics
    );
    assert_eq!(tool_calls(&triggered)[0].tool(), "save");
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("status")
            .status(),
        MutationState::Loading
    );
    let persisted_before = session.persisted_state();

    let resolved = session.dispatch(Command::ResolveTool {
        request_id: query_request,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("n", number(999.0))]))),
    });
    assert_eq!(resolved.revision, 2);
    assert!(resolved.effects.is_empty(), "{:?}", resolved.effects);
    assert!(resolved.events.is_empty(), "{:?}", resolved.events);
    assert!(
        resolved
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        resolved.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert!(session.snapshot().query_statuses().is_empty());
    assert!(session.snapshot().mutation_statuses().is_empty());
    assert_eq!(session.persisted_state(), persisted_before);

    let recovered = session.apply_edit("root = Stack([Text(\"recovered\")])\n");
    assert_eq!(
        recovered.revision, 3,
        "apply_edit must not be rejected by a stale suspended plan: {:?}",
        recovered.diagnostics
    );
    assert!(
        recovered
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        recovered.diagnostics
    );
    assert_eq!(
        text_at(&session, "root.children[0]"),
        Some(string("recovered"))
    );
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("status")
            .status(),
        MutationState::Idle
    );
}

#[test]
fn mutation_expressions_auto_declare_undeclared_reads_into_state_and_persistence() {
    let runtime = runtime_with_tools(&["save"]);
    let source = r#"$keep = "kept"
root = Stack([go])
go = Button("Go", Action([@Run(save)]))
save = Mutation($toolRead == null ? "save" : "save", { title: $argsRead })
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    assert!(
        triggered.diagnostics.is_empty(),
        "{:?}",
        triggered.diagnostics
    );
    let request_id = tool_calls(&triggered)[0].request_id();
    for key in ["$toolRead", "$argsRead"] {
        assert_eq!(
            session.snapshot().state().get(key),
            Some(&Value::Null),
            "missing auto-declared {key} in snapshot state"
        );
        assert_eq!(
            session.snapshot().state_defaults().get(key),
            Some(&Value::Null),
            "missing auto-declared {key} in snapshot state defaults"
        );
    }

    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(resolved.revision, 2);
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );
    let declared = session.replace_source(
        r#"$keep = "kept"
$toolRead = "tool"
$argsRead = "args"
root = Stack([Text($toolRead + $argsRead)])
"#,
    );
    assert!(
        declared.diagnostics.is_empty(),
        "{:?}",
        declared.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$toolRead"),
        Some(&string("tool"))
    );
    assert_eq!(
        session.snapshot().state().get("$argsRead"),
        Some(&string("args"))
    );
}

#[test]
fn resumed_plan_recomputes_form_analysis_after_intervening_query_resolution() {
    let runtime = runtime_with_tools(&["save", "fetchStats"]);
    let source = r#"root = Stack([contact, statusText])
contact = Form(stats.name, [totalField, send])
totalField = Input("total", "Total", stats.label)
send = Button("Send", Action([@Run(save), @ToAssistant("saved")]))
statusText = Text(save.status)
save = Mutation("save", {})
stats = Query("fetchStats", {}, {name: "draftForm", label: "draft"})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let calls = tool_calls(&open);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "fetchStats");
    let query_request = calls[0].request_id();
    assert_eq!(
        session
            .snapshot()
            .form(&target("root.children[0]"))
            .expect("form")
            .name(),
        "draftForm"
    );

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0].children[1]"),
    });
    assert_eq!(triggered.revision, 1);
    assert!(
        triggered.diagnostics.is_empty(),
        "{:?}",
        triggered.diagnostics
    );
    let mutation_request = tool_calls(&triggered)[0].request_id();
    assert_ne!(mutation_request, query_request);

    let query_resolved = session.dispatch(Command::ResolveTool {
        request_id: query_request,
        outcome: ToolOutcome::Success(Value::Object(object(vec![
            ("name", string("resolvedForm")),
            ("label", string("live")),
        ]))),
    });
    assert_eq!(query_resolved.revision, 2);
    assert!(
        query_resolved.diagnostics.is_empty(),
        "{:?}",
        query_resolved.diagnostics
    );
    assert_eq!(
        session
            .snapshot()
            .form(&target("root.children[0]"))
            .expect("form")
            .name(),
        "resolvedForm"
    );

    let mutation_resolved = session.dispatch(Command::ResolveTool {
        request_id: mutation_request,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(mutation_resolved.revision, 3);
    assert!(
        mutation_resolved.diagnostics.is_empty(),
        "{:?}",
        mutation_resolved.diagnostics
    );
    assert_eq!(mutation_resolved.events.len(), 1);
    let event = &mutation_resolved.events[0];
    assert_eq!(
        event.kind(),
        &HostEventKind::ContinueConversation {
            message: "saved".to_owned(),
            context: None,
        }
    );
    assert_eq!(
        event.form_name(),
        Some("resolvedForm"),
        "resumed event must use the current form analysis"
    );
    let total = match event.form_state().get("total") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected total field entry, got {other:?}"),
    };
    assert_eq!(
        total.get("value"),
        Some(&string("live")),
        "resumed event must report the current query-derived field value"
    );
    assert_eq!(total.get("componentType"), Some(&string("input")));
}

#[test]
fn mutation_evaluation_step_overflow_after_set_aborts_atomically_and_recovers() {
    let expensive =
        "@Count(@Filter([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20], \"\", \">\", 0))";
    let source = format!(
        "$flag = false\nroot = Stack([go, statusText])\ngo = Button(\"Go\", Action([@Set($flag, true), @ToAssistant(\"before\"), @Run(save)]))\nstatusText = Text(save.status + \":\" + ($flag ? \"set\" : \"unset\"))\nsave = Mutation(\"save\", {{ title: $flag ? {expensive} : \"cheap\" }})\n"
    );
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["save"]);
    config.limits = Limits::default().with_max_eval_steps(40);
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
        text_at(&session, "root.children[1]"),
        Some(string("idle:unset"))
    );
    let snapshot_before = session.snapshot().clone();
    let persisted_before = session.persisted_state();

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 0);
    assert!(triggered.effects.is_empty(), "{:?}", triggered.effects);
    assert!(triggered.events.is_empty(), "{:?}", triggered.events);
    assert!(
        triggered
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        triggered.diagnostics
    );
    assert_eq!(session.snapshot(), &snapshot_before);
    assert_eq!(session.persisted_state(), persisted_before);
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false)),
        "aborted action must not commit its state write"
    );
    let status = session.snapshot().mutation_status("save").expect("status");
    assert_eq!(status.status(), MutationState::Idle);
    assert_eq!(status.error(), None);

    let recovered = session.replace_source("root = Stack([Text(\"recovered\")])\n");
    assert_eq!(recovered.revision, 1);
    assert!(
        recovered
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        recovered.diagnostics
    );
    assert!(recovered.effects.is_empty(), "{:?}", recovered.effects);
    assert!(recovered.events.is_empty(), "{:?}", recovered.events);
    assert!(session.snapshot().evaluated_tree().root().is_some());
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false))
    );
}
