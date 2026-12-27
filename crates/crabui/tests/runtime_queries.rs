//! Public-API tests for Query lifecycle, tool effects, and host refresh.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    Command, HostEffect, Object, PersistedMessageState, RequestId, Runtime, RuntimeConfig,
    RuntimeMode, RuntimeProfile, ToolCatalog, ToolKind, ToolOutcome, ToolRequest, Value,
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

fn tool_calls(outcome: &crabui::RuntimeOutcome) -> Vec<&ToolRequest> {
    outcome
        .effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::ToolCall(request) => Some(request),
            HostEffect::Refresh(_) => None,
        })
        .collect()
}

#[test]
fn ready_emits_query_tool_calls_in_source_order_and_resolves_success() {
    let runtime = runtime_with_tools(&["listTickets", "fetchStats"]);
    let source = "$status = \"open\"\nroot = Stack([Text(tickets.rows[0].title), Text(stats.count + \"\")])\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\nstats = Query(\"fetchStats\", {}, {count: 0})\n";

    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(open.mode, RuntimeMode::Ready);
    assert_eq!(open.revision, 0);
    assert!(open.events.is_empty());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let requests = tool_calls(&open);
    assert_eq!(
        requests.iter().map(|request| request.tool()).collect::<Vec<_>>(),
        ["listTickets", "fetchStats"]
    );
    assert_eq!(requests[0].kind(), ToolKind::Query);
    assert_eq!(requests[1].kind(), ToolKind::Query);
    assert_eq!(
        requests[0].arguments().get("status"),
        Some(&string("open"))
    );
    assert!(requests[1].arguments().is_empty());
    assert_ne!(requests[0].request_id(), requests[1].request_id());

    let statuses = session.snapshot().query_statuses();
    assert_eq!(
        statuses.iter().map(|status| status.name()).collect::<Vec<_>>(),
        ["tickets", "stats"]
    );
    let tickets = session.snapshot().query_status("tickets").expect("tickets status");
    assert!(tickets.loading());
    assert!(!tickets.refetching());
    assert!(tickets.errors().is_empty());
    assert_eq!(tickets.latest_data(), None);
    let Value::Object(defaults) = tickets.data() else {
        panic!("expected object defaults, got {:?}", tickets.data());
    };
    assert_eq!(
        defaults.get("rows"),
        Some(&Value::Array(vec![Value::Object(object(vec![("title", string("default"))]))]))
    );
    let stats = session.snapshot().query("stats").expect("stats alias");
    assert_eq!(stats.generation(), 1);

    let resolved = session.dispatch(Command::ResolveTool {
        request_id: requests[0].request_id(),
        outcome: ToolOutcome::Success(Value::Object(object(vec![
            ("rows", Value::Array(vec![Value::Object(object(vec![("title", string("Real"))]))])),
        ]))),
    });
    assert_eq!(resolved.mode, RuntimeMode::Ready);
    assert_eq!(resolved.revision, 1);
    assert!(resolved.effects.is_empty());
    assert!(resolved.events.is_empty());
    assert!(resolved.diagnostics.is_empty(), "{:?}", resolved.diagnostics);

    let tickets = session.snapshot().query_status("tickets").expect("tickets status");
    assert!(!tickets.loading());
    assert!(!tickets.refetching());
    assert!(tickets.errors().is_empty());
    let Value::Object(data) = tickets.data() else {
        panic!("expected object data, got {:?}", tickets.data());
    };
    assert_eq!(
        data.get("rows"),
        Some(&Value::Array(vec![Value::Object(object(vec![("title", string("Real"))]))]))
    );
    assert_eq!(session.snapshot().query_status("stats").expect("stats").loading(), true);

    let root = session.snapshot().evaluated_tree().root().expect("root");
    let crabui::Node::Component(stack) = root else { panic!("expected Stack") };
    let first_text = match &stack.children()[0] {
        crabui::Node::Component(text) => text.prop("text").cloned(),
        other => panic!("expected Text child, got {other:?}"),
    };
    assert_eq!(first_text, Some(crabui::Node::Value(string("Real"))));
    let _ = number(0.0);
    let _: RequestId = requests[0].request_id();
}
