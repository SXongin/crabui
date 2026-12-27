//! Public-API tests for Query lifecycle, tool effects, and host refresh.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    Command, HostEffect, Limits, Object, PersistedMessageState, RequestId, Runtime, RuntimeConfig,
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

fn query_request_id(sequence: u64) -> RequestId {
    RequestId::new((1u64 << 63) | sequence)
}

fn old_encoding_query_request_id(serial: u64, generation: u64) -> RequestId {
    RequestId::new((1u64 << 63) | (serial << 32) | generation)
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

fn expensive_expression() -> String {
    format!(
        "@Count(@Filter([{}], \"\", \">\", 0))",
        (1..=64)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",")
    )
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
        requests
            .iter()
            .map(|request| request.tool())
            .collect::<Vec<_>>(),
        ["listTickets", "fetchStats"]
    );
    assert_eq!(requests[0].kind(), ToolKind::Query);
    assert_eq!(requests[1].kind(), ToolKind::Query);
    assert_eq!(requests[0].arguments().get("status"), Some(&string("open")));
    assert!(requests[1].arguments().is_empty());
    assert_ne!(requests[0].request_id(), requests[1].request_id());

    let statuses = session.snapshot().query_statuses();
    assert_eq!(
        statuses
            .iter()
            .map(|status| status.name())
            .collect::<Vec<_>>(),
        ["tickets", "stats"]
    );
    let tickets = session
        .snapshot()
        .query_status("tickets")
        .expect("tickets status");
    assert!(tickets.loading());
    assert!(!tickets.refetching());
    assert!(tickets.errors().is_empty());
    assert_eq!(tickets.latest_data(), None);
    let Value::Object(defaults) = tickets.data() else {
        panic!("expected object defaults, got {:?}", tickets.data());
    };
    assert_eq!(
        defaults.get("rows"),
        Some(&Value::Array(vec![Value::Object(object(vec![(
            "title",
            string("default")
        )]))]))
    );
    let stats = session.snapshot().query("stats").expect("stats alias");
    assert_eq!(stats.generation(), 1);

    let resolved = session.dispatch(Command::ResolveTool {
        request_id: requests[0].request_id(),
        outcome: ToolOutcome::Success(Value::Object(object(vec![(
            "rows",
            Value::Array(vec![Value::Object(object(vec![("title", string("Real"))]))]),
        )]))),
    });
    assert_eq!(resolved.mode, RuntimeMode::Ready);
    assert_eq!(resolved.revision, 1);
    assert!(resolved.effects.is_empty());
    assert!(resolved.events.is_empty());
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );

    let tickets = session
        .snapshot()
        .query_status("tickets")
        .expect("tickets status");
    assert!(!tickets.loading());
    assert!(!tickets.refetching());
    assert!(tickets.errors().is_empty());
    let Value::Object(data) = tickets.data() else {
        panic!("expected object data, got {:?}", tickets.data());
    };
    assert_eq!(
        data.get("rows"),
        Some(&Value::Array(vec![Value::Object(object(vec![(
            "title",
            string("Real")
        )]))]))
    );
    assert!(
        session
            .snapshot()
            .query_status("stats")
            .expect("stats")
            .loading()
    );

    let root = session.snapshot().evaluated_tree().root().expect("root");
    let crabui::Node::Component(stack) = root else {
        panic!("expected Stack")
    };
    let first_text = match &stack.children()[0] {
        crabui::Node::Component(text) => text.prop("text").cloned(),
        other => panic!("expected Text child, got {other:?}"),
    };
    assert_eq!(first_text, Some(crabui::Node::Value(string("Real"))));
    let _ = number(0.0);
    let _: RequestId = requests[0].request_id();
}

#[test]
fn missing_query_tool_fails_immediately_with_ordered_catalog_hint_and_defaults() {
    let runtime = runtime_with_tools(&["Search", "listTickets", "summarize"]);
    let source = "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listtickets\", {status: \"open\"}, {rows: [{title: \"default\"}]})\n";
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(open.revision, 0);
    assert!(tool_calls(&open).is_empty());
    assert_eq!(open.effects.len(), 0);
    assert_eq!(session.snapshot().diagnostics(), &open.diagnostics);
    let diagnostic = &open.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Query);
    assert_eq!(diagnostic.code(), "tool-not-found");
    assert_eq!(diagnostic.statement_id(), Some("tickets"));
    assert_eq!(diagnostic.tool_name(), Some("listtickets"));
    let hint = diagnostic.hint().expect("hint");
    let search = hint.find("Search").expect("Search in hint");
    let list = hint.find("listTickets").expect("listTickets in hint");
    let summarize = hint.find("summarize").expect("summarize in hint");
    assert!(
        search < list && list < summarize,
        "hint must keep catalog order: {hint}"
    );

    let status = session.snapshot().query_status("tickets").expect("status");
    assert!(!status.loading());
    assert!(!status.refetching());
    assert_eq!(status.errors(), &open.diagnostics);
    let Value::Object(data) = status.data() else {
        panic!("expected defaults, got {:?}", status.data());
    };
    assert_eq!(
        data.get("rows"),
        Some(&Value::Array(vec![Value::Object(object(vec![(
            "title",
            string("default")
        )]))]))
    );
}

#[test]
fn missing_query_tool_fails_fast_before_expensive_arguments_and_refresh_under_limit() {
    let expensive = expensive_expression();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["Search", "listTickets"]);
    config.limits = Limits::default().with_max_eval_steps(16);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let source = format!(
        "root = Stack([Text(q.label)])\nq = Query(\"listtickets\", {{ n: {expensive} }}, {{ label: \"default\" }}, {expensive})\n"
    );
    let (session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert_eq!(open.mode, RuntimeMode::Ready);
    assert_eq!(open.revision, 0);
    assert!(tool_calls(&open).is_empty());
    assert!(open.effects.is_empty(), "{:?}", open.effects);
    assert!(open.events.is_empty(), "{:?}", open.events);
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    let diagnostic = open
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "tool-not-found")
        .expect("tool-not-found diagnostic");
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Query);
    assert_eq!(diagnostic.statement_id(), Some("q"));
    assert_eq!(diagnostic.tool_name(), Some("listtickets"));
    let hint = diagnostic.hint().expect("catalog hint");
    let search = hint.find("Search").expect("Search in hint");
    let list = hint.find("listTickets").expect("listTickets in hint");
    assert!(search < list, "hint must keep catalog order: {hint}");

    let status = session.snapshot().query_status("q").expect("status");
    assert!(!status.loading());
    assert!(!status.refetching());
    assert_eq!(status.tool(), Some("listtickets"));
    assert_eq!(status.errors().len(), 1);
    assert_eq!(status.errors()[0].code(), "tool-not-found");
    assert_eq!(
        status.data(),
        &Value::Object(object(vec![("label", string("default"))]))
    );
    assert_eq!(status.default_data(), status.data());
}

#[test]
fn missing_query_tool_dependency_refetch_fails_fast_and_keeps_last_data() {
    let expensive = expensive_expression();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["listTickets"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let source = format!(
        "$status = \"open\"\nroot = Stack([field, Text(q.label)])\nfield = Input(\"status\", \"Status\", $status)\nq = Query($status == \"open\" ? \"listTickets\" : \"listtickets\", {{ n: $status == \"open\" ? 1 : {expensive} }}, {{ label: \"default\" }})\n"
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let calls = tool_calls(&open);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "listTickets");
    let request_id = calls[0].request_id();
    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("label", string("real"))]))),
    });
    assert_eq!(resolved.revision, 1);
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );
    assert_eq!(
        session
            .snapshot()
            .query_status("q")
            .expect("status")
            .latest_data(),
        Some(&Value::Object(object(vec![("label", string("real"))])))
    );

    let changed = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("path"),
        value: string("closed"),
    });
    assert_eq!(changed.mode, RuntimeMode::Ready);
    assert_eq!(changed.revision, 2);
    assert!(changed.effects.is_empty(), "{:?}", changed.effects);
    assert!(changed.events.is_empty(), "{:?}", changed.events);
    assert!(
        changed
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        changed.diagnostics
    );
    let diagnostic = changed
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "tool-not-found")
        .expect("tool-not-found diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("q"));
    assert_eq!(diagnostic.tool_name(), Some("listtickets"));
    assert!(changed.effects.is_empty(), "no tool or refresh effect");
    let status = session.snapshot().query_status("q").expect("status");
    assert!(!status.loading());
    assert!(!status.refetching());
    assert_eq!(status.tool(), Some("listtickets"));
    assert_eq!(status.errors()[0].code(), "tool-not-found");
    assert_eq!(
        status.latest_data(),
        Some(&Value::Object(object(vec![("label", string("real"))])))
    );
    assert_eq!(
        status.data(),
        &Value::Object(object(vec![("label", string("real"))]))
    );
    assert_eq!(
        status.default_data(),
        &Value::Object(object(vec![("label", string("default"))]))
    );
}

#[test]
fn missing_query_tool_refresh_command_fails_fast_before_expensive_expressions() {
    let expensive = expensive_expression();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["listTickets"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let source = format!(
        "$flag = false\nargs = {{ n: $flag ? {expensive} : 1 }}\nrefreshExpr = $flag ? {expensive} : 5\nroot = Stack([go, Text(q.label)])\ngo = Button(\"Go\", Action([@Set($flag, true)]))\nq = Query($flag ? \"listtickets\" : \"listTickets\", args, {{ label: \"default\" }}, refreshExpr)\n"
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let calls = tool_calls(&open);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "listTickets");
    assert!(
        open.effects
            .iter()
            .any(|effect| matches!(effect, HostEffect::Refresh(_))),
        "{:?}",
        open.effects
    );
    let request_id = calls[0].request_id();
    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("label", string("real"))]))),
    });
    assert_eq!(resolved.revision, 1);
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );

    let toggled = session.dispatch(Command::TriggerAction {
        component: "root.children[0]".parse().expect("path"),
    });
    assert_eq!(toggled.revision, 2);
    assert!(toggled.diagnostics.is_empty(), "{:?}", toggled.diagnostics);
    assert!(toggled.effects.is_empty(), "{:?}", toggled.effects);

    let refreshed = session.dispatch(Command::Refresh {
        query: "q".to_owned(),
    });
    assert_eq!(refreshed.mode, RuntimeMode::Ready);
    assert_eq!(refreshed.revision, 3);
    assert!(refreshed.effects.is_empty(), "{:?}", refreshed.effects);
    assert!(refreshed.events.is_empty(), "{:?}", refreshed.events);
    assert!(
        refreshed
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        refreshed.diagnostics
    );
    let diagnostic = refreshed
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "tool-not-found")
        .expect("tool-not-found diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("q"));
    assert_eq!(diagnostic.tool_name(), Some("listtickets"));
    let status = session.snapshot().query_status("q").expect("status");
    assert!(!status.loading());
    assert!(!status.refetching());
    assert_eq!(status.tool(), Some("listtickets"));
    assert_eq!(status.errors()[0].code(), "tool-not-found");
    assert_eq!(
        status.data(),
        &Value::Object(object(vec![("label", string("real"))]))
    );
    assert_eq!(
        status.default_data(),
        &Value::Object(object(vec![("label", string("default"))]))
    );
}

#[test]
fn missing_query_tool_run_action_fails_fast_before_expensive_expressions() {
    let expensive = expensive_expression();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["listTickets"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let source = format!(
        "$flag = false\nargs = {{ n: $flag ? {expensive} : 1 }}\nrefreshExpr = $flag ? {expensive} : 5\nroot = Stack([go, Text(q.label)])\ngo = Button(\"Go\", Action([@Set($flag, true), @Run(q)]))\nq = Query($flag ? \"listtickets\" : \"listTickets\", args, {{ label: \"default\" }}, refreshExpr)\n"
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let calls = tool_calls(&open);
    assert_eq!(calls.len(), 1);
    let request_id = calls[0].request_id();
    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("label", string("real"))]))),
    });
    assert_eq!(resolved.revision, 1);
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );

    let triggered = session.dispatch(Command::TriggerAction {
        component: "root.children[0]".parse().expect("path"),
    });
    assert_eq!(triggered.mode, RuntimeMode::Ready);
    assert_eq!(triggered.revision, 2);
    assert!(triggered.effects.is_empty(), "{:?}", triggered.effects);
    assert!(triggered.events.is_empty(), "{:?}", triggered.events);
    assert!(
        triggered
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        triggered.diagnostics
    );
    let diagnostic = triggered
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "tool-not-found")
        .expect("tool-not-found diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("q"));
    assert_eq!(diagnostic.tool_name(), Some("listtickets"));
    let status = session.snapshot().query_status("q").expect("status");
    assert!(!status.loading());
    assert!(!status.refetching());
    assert_eq!(status.tool(), Some("listtickets"));
    assert_eq!(status.errors()[0].code(), "tool-not-found");
    assert_eq!(
        status.data(),
        &Value::Object(object(vec![("label", string("real"))]))
    );
    assert_eq!(
        status.default_data(),
        &Value::Object(object(vec![("label", string("default"))]))
    );
}

#[test]
fn query_tool_expression_step_overflow_still_aborts_with_limit_exceeded() {
    let expensive = expensive_expression();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["listTickets"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let source =
        format!("root = Text(\"ok\")\nq = Query({expensive}, {{}}, {{ label: \"default\" }})\n");
    let (session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert_eq!(open.revision, 0);
    assert!(open.effects.is_empty(), "{:?}", open.effects);
    assert!(
        open.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    assert!(
        open.diagnostics.iter().all(|diagnostic| {
            diagnostic.code() != "tool-not-found" && diagnostic.code() != "runtime-error"
        }),
        "{:?}",
        open.diagnostics
    );
    assert!(session.snapshot().query_statuses().is_empty());
}

#[test]
fn known_query_tool_expensive_refresh_still_aborts_with_limit_exceeded() {
    let expensive = expensive_expression();
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["listTickets"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");
    let source = format!(
        "root = Text(\"ok\")\nq = Query(\"listTickets\", {{}}, {{ label: \"default\" }}, {expensive})\n"
    );
    let (session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert_eq!(open.revision, 0);
    assert!(open.effects.is_empty(), "{:?}", open.effects);
    assert!(
        open.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    assert!(session.snapshot().query_statuses().is_empty());
}

#[test]
fn invalid_query_tool_or_arguments_fail_before_expensive_expressions() {
    let expensive = expensive_expression();
    let make_runtime = || {
        let mut config = RuntimeConfig::default();
        config.profile = RuntimeProfile::reference();
        config.tools = ToolCatalog::from_iter(["listTickets"]);
        config.limits = Limits::default().with_max_eval_steps(40);
        Runtime::new(load_validated_library(), config).expect("valid runtime")
    };

    let tool_source = format!(
        "root = Stack([Text(q.label)])\nq = Query(5, {{ n: {expensive} }}, {{ label: \"default\" }}, {expensive})\n"
    );
    let (session, open) = make_runtime().ready(&tool_source, PersistedMessageState::default());
    assert!(open.effects.is_empty(), "{:?}", open.effects);
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    let diagnostic = open
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "runtime-error")
        .expect("runtime-error diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("q"));
    let status = session.snapshot().query_status("q").expect("status");
    assert_eq!(status.tool(), None);
    assert_eq!(
        status.data(),
        &Value::Object(object(vec![("label", string("default"))]))
    );

    let args_source = format!(
        "root = Stack([Text(q.label)])\nq = Query(\"listTickets\", 5, {{ label: \"default\" }}, {expensive})\n"
    );
    let (session, open) = make_runtime().ready(&args_source, PersistedMessageState::default());
    assert!(open.effects.is_empty(), "{:?}", open.effects);
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    let diagnostic = open
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "runtime-error")
        .expect("runtime-error diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("q"));
    assert_eq!(diagnostic.tool_name(), Some("listTickets"));
    let status = session.snapshot().query_status("q").expect("status");
    assert_eq!(status.tool(), Some("listTickets"));
    assert_eq!(
        status.data(),
        &Value::Object(object(vec![("label", string("default"))]))
    );
}

#[test]
fn query_argument_expression_diagnostic_is_propagated_with_tool_request_once() {
    let runtime = runtime_with_tools(&["lookup"]);
    let source = "root = Stack([Text(q.filter == null ? \"none\" : \"set\")])\nq = Query(\"lookup\", {filter: @NoSuchFunction()}, {filter: null})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(open.revision, 0);
    let diagnostics: Vec<_> = open
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code() == "unknown-function")
        .collect();
    assert_eq!(diagnostics.len(), 1, "{:?}", open.diagnostics);
    let diagnostic = diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Parser);
    assert_eq!(diagnostic.statement_id(), Some("q"));
    assert_eq!(session.snapshot().diagnostics(), &open.diagnostics);

    let calls = tool_calls(&open);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "lookup");
    assert_eq!(calls[0].kind(), ToolKind::Query);
    assert_eq!(calls[0].arguments().len(), 1);
    assert_eq!(calls[0].arguments().get("filter"), Some(&Value::Null));
    let request_id = calls[0].request_id();
    let status = session.snapshot().query_status("q").expect("status");
    assert!(status.loading());
    assert!(status.errors().is_empty(), "{:?}", status.errors());

    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("ok", Value::Bool(true))]))),
    });
    assert_eq!(resolved.revision, 1);
    assert!(
        resolved.diagnostics.is_empty(),
        "unchanged diagnostics must not repeat in the outcome: {:?}",
        resolved.diagnostics
    );
    assert_eq!(session.snapshot().diagnostics(), &open.diagnostics);
    assert_eq!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code() == "unknown-function")
            .count(),
        1
    );

    let persisted = session.persisted_state();
    let (reopened, reopened_open) = runtime.ready(source, persisted);
    assert_eq!(
        reopened_open
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code() == "unknown-function")
            .count(),
        1,
        "{:?}",
        reopened_open.diagnostics
    );
    assert_eq!(
        reopened
            .snapshot()
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code() == "unknown-function")
            .count(),
        1
    );
    let calls = tool_calls(&reopened_open);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "lookup");
    assert_eq!(calls[0].arguments().get("filter"), Some(&Value::Null));
}

#[test]
fn query_default_and_refresh_expression_diagnostics_are_propagated_once() {
    let runtime = runtime_with_tools(&["lookup"]);
    let source = "root = Text(\"ok\")\nq = Query(\"lookup\", {a: 1}, {value: @NoSuchDefault()}, @NoSuchRefresh())\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(open.revision, 0);
    assert_eq!(open.diagnostics.len(), 2, "{:?}", open.diagnostics);
    assert_eq!(
        open.diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code())
            .collect::<Vec<_>>(),
        ["unknown-function", "unknown-function"]
    );
    assert!(
        open.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message().contains("@NoSuchDefault"))
    );
    assert!(
        open.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message().contains("@NoSuchRefresh"))
    );
    assert_eq!(session.snapshot().diagnostics(), &open.diagnostics);
    let calls = tool_calls(&open);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "lookup");
    assert_eq!(calls[0].arguments().get("a"), Some(&number(1.0)));
    assert!(
        !open
            .effects
            .iter()
            .any(|effect| matches!(effect, HostEffect::Refresh(_))),
        "{:?}",
        open.effects
    );
    let status = session.snapshot().query_status("q").expect("status");
    assert!(status.loading());
    assert_eq!(status.generation(), 1);
    let Value::Object(defaults) = status.default_data() else {
        panic!("expected object defaults, got {:?}", status.default_data());
    };
    assert_eq!(defaults.get("value"), Some(&Value::Null));

    let refreshed = session.dispatch(Command::Refresh {
        query: "q".to_owned(),
    });
    assert_eq!(refreshed.revision, 1);
    assert!(
        refreshed.diagnostics.is_empty(),
        "unchanged diagnostics must not repeat across refresh: {:?}",
        refreshed.diagnostics
    );
    assert_eq!(tool_calls(&refreshed).len(), 1);
    assert_eq!(
        session.snapshot().diagnostics(),
        open.diagnostics.as_slice(),
        "snapshot must keep each expression diagnostic exactly once"
    );
}

#[test]
fn query_dependency_refetch_and_run_action_propagate_expression_diagnostics_once() {
    let runtime = runtime_with_tools(&["lookup"]);
    let source = r#"$dep = "ok"
$bad = false
root = Stack([toggle, run, Text(q1.filter == null ? "none" : q1.filter), Text(q2.filter == null ? "none" : q2.filter)])
toggle = Button("Toggle", Action([@Set($dep, "bad"), @Set($bad, true)]))
run = Button("Run", Action([@Run(q2)]))
args2 = {filter: $bad ? @NoSuchFunction() : "ok"}
q1 = Query("lookup", {filter: $dep == "ok" ? "good" : @NoSuchDep()}, {filter: null})
q2 = Query("lookup", args2, {filter: null})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    assert_eq!(tool_calls(&open).len(), 2);

    let toggled = session.dispatch(Command::TriggerAction {
        component: "root.children[0]".parse().expect("path"),
    });
    assert_eq!(toggled.revision, 1);
    assert_eq!(toggled.diagnostics.len(), 1, "{:?}", toggled.diagnostics);
    assert!(toggled.diagnostics[0].message().contains("@NoSuchDep"));
    assert_eq!(toggled.diagnostics[0].statement_id(), Some("q1"));
    assert_eq!(session.snapshot().diagnostics(), &toggled.diagnostics);
    let calls = tool_calls(&toggled);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "lookup");
    assert_eq!(calls[0].arguments().get("filter"), Some(&Value::Null));

    let ran = session.dispatch(Command::TriggerAction {
        component: "root.children[1]".parse().expect("path"),
    });
    assert_eq!(ran.revision, 2);
    assert_eq!(ran.diagnostics.len(), 1, "{:?}", ran.diagnostics);
    assert!(ran.diagnostics[0].message().contains("@NoSuchFunction"));
    assert_eq!(ran.diagnostics[0].statement_id(), Some("args2"));
    let calls = tool_calls(&ran);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].arguments().get("filter"), Some(&Value::Null));
    let snapshot = session.snapshot();
    assert_eq!(
        snapshot.diagnostics().len(),
        2,
        "{:?}",
        snapshot.diagnostics()
    );
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .map(|diagnostic| (diagnostic.statement_id(), diagnostic.message()))
            .collect::<Vec<_>>(),
        [
            (Some("q1"), toggled.diagnostics[0].message()),
            (Some("args2"), ran.diagnostics[0].message()),
        ]
    );

    let reran = session.dispatch(Command::TriggerAction {
        component: "root.children[1]".parse().expect("path"),
    });
    assert_eq!(reran.revision, 3);
    assert!(
        reran.diagnostics.is_empty(),
        "unchanged diagnostics must not repeat across @Run: {:?}",
        reran.diagnostics
    );
    assert_eq!(tool_calls(&reran).len(), 1);
    assert_eq!(session.snapshot().diagnostics().len(), 2);
}

#[test]
fn query_tool_expression_diagnostic_is_propagated_once_with_failure() {
    let runtime = runtime_with_tools(&["lookup"]);
    let source = "root = Text(\"ok\")\nq = Query(@NoSuchFunction(), {}, {})\n";
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(open.revision, 0);
    assert!(tool_calls(&open).is_empty());
    assert!(open.effects.is_empty(), "{:?}", open.effects);
    let codes: Vec<_> = open
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code())
        .collect();
    assert_eq!(
        codes,
        ["unknown-function", "runtime-error"],
        "{:?}",
        open.diagnostics
    );
    assert_eq!(session.snapshot().diagnostics(), &open.diagnostics);
    let status = session.snapshot().query_status("q").expect("status");
    assert_eq!(status.errors().len(), 1);
    assert_eq!(status.errors()[0].code(), "runtime-error");
    assert_eq!(status.tool(), None);
}

#[test]
fn resolving_unknown_or_already_resolved_request_ids_is_a_diagnostic_noop() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "root = Stack([Text(\"ok\")])\ntickets = Query(\"listTickets\", {}, {})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let request_id = tool_calls(&open)[0].request_id();

    let unknown = session.dispatch(Command::ResolveTool {
        request_id: RequestId::new(999),
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(unknown.revision, 0);
    assert_eq!(unknown.diagnostics.len(), 1);
    assert_eq!(
        unknown.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(unknown.diagnostics[0].code(), "runtime-error");

    let before = session.snapshot().clone();
    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("rows", Value::Array(vec![]))]))),
    });
    assert_eq!(resolved.revision, 1);
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );

    let repeated = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("rows", Value::Array(vec![]))]))),
    });
    assert_eq!(repeated.revision, 1);
    assert_eq!(repeated.diagnostics.len(), 1);
    assert_eq!(
        repeated.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(repeated.diagnostics[0].code(), "runtime-error");
    assert_ne!(session.snapshot(), &before);
    assert_eq!(session.snapshot().revision(), 1);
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

#[test]
fn literal_query_dependencies_refetch_and_referenced_state_does_not() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "$status = \"open\"\n$other = \"a\"\nroot = Stack([statusField, otherField, go, Text(tickets.rows[0].title)])\nstatusField = Input(\"status\", \"Status\", $status)\notherField = Input(\"other\", \"Other\", $other)\ngo = Button(\"Go\", Action([@Run(tickets), @ToAssistant(\"after\")]))\ntickets = Query(\"listTickets\", {status: $status, filter: helper}, {rows: [{title: \"default\"}]})\nhelper = $other\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let first = tool_calls(&open);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].arguments().get("status"), Some(&string("open")));
    assert_eq!(first[0].arguments().get("filter"), Some(&string("a")));
    let first_id = first[0].request_id();
    assert_eq!(
        text_at(&session, "root.children[3]"),
        Some(string("default"))
    );

    let resolved = session.dispatch(Command::ResolveTool {
        request_id: first_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![(
            "rows",
            Value::Array(vec![Value::Object(object(vec![("title", string("One"))]))]),
        )]))),
    });
    assert_eq!(resolved.revision, 1);
    assert_eq!(text_at(&session, "root.children[3]"), Some(string("One")));

    // `$other` is reached through the `helper` statement, not written
    // literally in the Query args, so it must not refetch.
    let other_changed = session.dispatch(Command::FieldChange {
        target: "root.children[1]".parse().expect("path"),
        value: string("b"),
    });
    assert_eq!(other_changed.revision, 2);
    assert!(
        other_changed.effects.is_empty(),
        "{:?}",
        other_changed.effects
    );
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .generation(),
        1
    );

    // `@Run(tickets)` forces a fetch with current state and the remaining
    // action step still runs in the same outcome.
    let ran = session.dispatch(Command::TriggerAction {
        component: "root.children[2]".parse().expect("path"),
    });
    assert_eq!(ran.revision, 3);
    let ran_calls = tool_calls(&ran);
    assert_eq!(ran_calls.len(), 1);
    assert_eq!(
        ran_calls[0].arguments().get("status"),
        Some(&string("open"))
    );
    assert_eq!(ran_calls[0].arguments().get("filter"), Some(&string("b")));
    assert_eq!(ran.events.len(), 1);
    assert_eq!(
        ran.events[0].kind(),
        &crabui::HostEventKind::ContinueConversation {
            message: "after".to_owned(),
            context: None,
        }
    );
    let status = session.snapshot().query_status("tickets").expect("status");
    assert!(status.loading());
    assert!(status.refetching());
    assert_eq!(
        status.data().clone(),
        Value::Object(object(vec![(
            "rows",
            Value::Array(vec![Value::Object(object(vec![("title", string("One"))]))]),
        )]))
    );
    assert_eq!(text_at(&session, "root.children[3]"), Some(string("One")));

    // Changing a literal dependency refetches in that revision.
    let status_changed = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("path"),
        value: string("closed"),
    });
    assert_eq!(status_changed.revision, 4);
    let refetch = tool_calls(&status_changed);
    assert_eq!(refetch.len(), 1);
    assert_eq!(
        refetch[0].arguments().get("status"),
        Some(&string("closed"))
    );
    assert_eq!(refetch[0].arguments().get("filter"), Some(&string("b")));
    assert_eq!(text_at(&session, "root.children[3]"), Some(string("One")));
    assert!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .refetching()
    );
}

#[test]
fn reserved_query_metadata_keys_are_unreadable_from_expressions() {
    let runtime = reference_runtime();
    let source = "root = Stack([Text(tickets.__openui_loading == null ? \"blocked\" : \"leaked\"), Text(tickets.__openui_refetching == null ? \"blocked\" : \"leaked\"), Text(tickets.__openui_errors == null ? \"blocked\" : \"leaked\")])\ntickets = Query(\"listTickets\", {}, {rows: []})\n";
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(open.diagnostics.len(), 1);
    assert_eq!(
        text_at(&session, "root.children[0]"),
        Some(string("blocked"))
    );
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("blocked"))
    );
    assert_eq!(
        text_at(&session, "root.children[2]"),
        Some(string("blocked"))
    );
}

fn error_row(body: &[u8]) -> Value {
    Value::Object(object(vec![(
        "rows",
        Value::Array(vec![Value::Object(object(vec![(
            "title",
            string(std::str::from_utf8(body).unwrap_or("bad")),
        )]))]),
    )]))
}

#[test]
fn stale_generations_are_discarded_and_tool_errors_keep_last_good_data() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "$status = \"open\"\nroot = Stack([statusField, Text(tickets.rows[0].title)])\nstatusField = Input(\"status\", \"Status\", $status)\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let first = tool_calls(&open)[0].request_id();
    let loaded = session.dispatch(Command::ResolveTool {
        request_id: first,
        outcome: ToolOutcome::Success(error_row(b"One")),
    });
    assert_eq!(loaded.revision, 1);
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("One")));

    let second_outcome = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("path"),
        value: string("closed"),
    });
    let second = tool_calls(&second_outcome)[0].request_id();
    assert_eq!(second_outcome.revision, 2);
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("One")));
    let status = session.snapshot().query_status("tickets").expect("status");
    assert!(status.loading());
    assert!(status.refetching());

    let third_outcome = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("path"),
        value: string("archived"),
    });
    let third = tool_calls(&third_outcome)[0].request_id();
    assert_eq!(third_outcome.revision, 3);
    assert_ne!(second, third);

    let before_stale = session.snapshot().clone();
    let stale = session.dispatch(Command::ResolveTool {
        request_id: second,
        outcome: ToolOutcome::Success(error_row(b"Stale")),
    });
    assert_eq!(stale.revision, 3);
    assert!(stale.effects.is_empty());
    assert!(stale.events.is_empty());
    assert!(stale.diagnostics.is_empty());
    assert_eq!(session.snapshot(), &before_stale);
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("One")));

    let failed = session.dispatch(Command::ResolveTool {
        request_id: third,
        outcome: ToolOutcome::Error(crabui::ToolError {
            code: Some("mcp-error".to_owned()),
            message: "upstream down".to_owned(),
        }),
    });
    assert_eq!(failed.revision, 4);
    assert!(failed.effects.is_empty());
    assert!(failed.events.is_empty());
    assert_eq!(failed.diagnostics.len(), 1);
    let diagnostic = &failed.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Query);
    assert_eq!(diagnostic.code(), "mcp-error");
    assert_eq!(diagnostic.statement_id(), Some("tickets"));
    assert_eq!(diagnostic.tool_name(), Some("listTickets"));
    assert_eq!(diagnostic.message(), "upstream down");
    let status = session.snapshot().query_status("tickets").expect("status");
    assert!(!status.loading());
    assert!(!status.refetching());
    assert_eq!(status.errors().len(), 1);
    assert_eq!(status.errors()[0], *diagnostic);
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("One")));
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .data(),
        &error_row(b"One")
    );

    let retry = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("path"),
        value: string("open"),
    });
    let retry_id = tool_calls(&retry)[0].request_id();
    assert_eq!(retry.revision, 5);
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .errors()
            .len(),
        1
    );
    let failed_again = session.dispatch(Command::ResolveTool {
        request_id: retry_id,
        outcome: ToolOutcome::Error(crabui::ToolError::new("plain failure")),
    });
    assert_eq!(failed_again.revision, 6);
    assert_eq!(failed_again.diagnostics.len(), 1);
    let diagnostic = &failed_again.diagnostics[0];
    assert_eq!(diagnostic.code(), "tool-error");
    assert_eq!(diagnostic.message(), "plain failure");
    assert_eq!(diagnostic.tool_name(), Some("listTickets"));
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("One")));

    let refresh = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("path"),
        value: string("closed"),
    });
    let refresh_id = tool_calls(&refresh)[0].request_id();
    let success = session.dispatch(Command::ResolveTool {
        request_id: refresh_id,
        outcome: ToolOutcome::Success(error_row(b"Two")),
    });
    assert_eq!(success.revision, 8);
    assert!(success.diagnostics.is_empty());
    let status = session.snapshot().query_status("tickets").expect("status");
    assert!(status.errors().is_empty());
    assert_eq!(status.data(), &error_row(b"Two"));
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("Two")));
}

fn refresh_schedules(outcome: &crabui::RuntimeOutcome) -> Vec<&crabui::RefreshSchedule> {
    outcome
        .effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::Refresh(schedule) => Some(schedule),
            HostEffect::ToolCall(_) => None,
        })
        .collect()
}

#[test]
fn positive_refresh_interval_emits_schedule_and_host_refresh_forces_fetch() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {page: 1}, {rows: [{title: \"default\"}]}, 5)\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(open.effects.len(), 2);
    let calls = tool_calls(&open);
    assert_eq!(calls.len(), 1);
    let first_request_id = calls[0].request_id();
    let schedules = refresh_schedules(&open);
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0].query(), "tickets");
    assert_eq!(schedules[0].statement_id(), "tickets");
    assert_eq!(schedules[0].generation(), 1);
    assert_eq!(schedules[0].interval_seconds(), 5.0);

    let resolved = session.dispatch(Command::ResolveTool {
        request_id: first_request_id,
        outcome: ToolOutcome::Success(error_row(b"One")),
    });
    assert_eq!(resolved.revision, 1);
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("One")));

    let refreshed = session.dispatch(Command::Refresh {
        query: "tickets".to_owned(),
    });
    assert_eq!(refreshed.revision, 2);
    assert_eq!(refreshed.effects.len(), 2);
    let calls = tool_calls(&refreshed);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "listTickets");
    assert_ne!(calls[0].request_id(), first_request_id);
    let schedules = refresh_schedules(&refreshed);
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0].generation(), 2);
    assert_eq!(schedules[0].interval_seconds(), 5.0);
    let status = session.snapshot().query_status("tickets").expect("status");
    assert!(status.loading());
    assert!(status.refetching());
    assert_eq!(status.generation(), 2);
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("One")));

    let before = session.snapshot().clone();
    let unknown = session.dispatch(Command::Refresh {
        query: "missing".to_owned(),
    });
    assert_eq!(unknown.revision, 2);
    assert!(unknown.effects.is_empty());
    assert_eq!(unknown.diagnostics.len(), 1);
    assert_eq!(
        unknown.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(unknown.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &before);
}

#[test]
fn non_positive_or_invalid_refresh_values_do_not_schedule() {
    let runtime = runtime_with_tools(&["a", "b", "c", "d"]);
    let source = "root = Stack([Text(q0.rows[0].x), Text(qneg.rows[0].x), Text(qnull.rows[0].x), Text(qstr.rows[0].x)])\nq0 = Query(\"a\", {}, {rows: [{x: \"0\"}]}, 0)\nqneg = Query(\"b\", {}, {rows: [{x: \"0\"}]}, -3)\nqnull = Query(\"c\", {}, {rows: [{x: \"0\"}]}, null)\nqstr = Query(\"d\", {}, {rows: [{x: \"0\"}]}, \"5\")\n";
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(tool_calls(&open).len(), 4);
    assert!(refresh_schedules(&open).is_empty());
    assert!(
        open.effects
            .iter()
            .all(|effect| matches!(effect, HostEffect::ToolCall(_)))
    );
    assert_eq!(session.snapshot().query_statuses().len(), 4);
}

#[test]
fn source_updates_preserve_unchanged_queries_and_refetch_changed_ones() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "$status = \"open\"\nroot = Stack([Text(\"a\"), Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let first = tool_calls(&open)[0].request_id();
    let loaded = session.dispatch(Command::ResolveTool {
        request_id: first,
        outcome: ToolOutcome::Success(error_row(b"One")),
    });
    assert_eq!(loaded.revision, 1);
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("One")));

    // Editing an unrelated statement (changing earlier statement lengths)
    // keeps the unchanged query result without refetching.
    let edited = session
        .apply_edit("root = Stack([Text(\"a much longer label\"), Text(tickets.rows[0].title)])\n");
    assert_eq!(edited.revision, 2);
    assert!(edited.effects.is_empty(), "{:?}", edited.effects);
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("One")));
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .generation(),
        1
    );

    // Full source replacement with an unchanged query definition also keeps
    // the result without refetching.
    let replaced = session.replace_source(
        "$status = \"open\"\nroot = Stack([Text(\"replacement\"), Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\n",
    );
    assert_eq!(replaced.revision, 3);
    assert!(replaced.effects.is_empty(), "{:?}", replaced.effects);
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("One")));
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .generation(),
        1
    );

    // Changing the query definition refetches while keeping the previous
    // result visible during the refetch.
    let changed = session.replace_source(
        "$status = \"open\"\nroot = Stack([Text(\"replacement\"), Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: $status, extra: 1}, {rows: [{title: \"default\"}]})\n",
    );
    assert_eq!(changed.revision, 4);
    let calls = tool_calls(&changed);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].arguments().get("extra"), Some(&number(1.0)));
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("One")));
    let status = session.snapshot().query_status("tickets").expect("status");
    assert!(status.loading());
    assert!(status.refetching());
    assert_eq!(status.generation(), 2);
    let changed_id = calls[0].request_id();
    session.dispatch(Command::ResolveTool {
        request_id: changed_id,
        outcome: ToolOutcome::Success(error_row(b"Two")),
    });
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("Two")));

    // Changing only the refresh definition also refetches and emits a new
    // schedule with the new interval.
    let refresh_changed = session.replace_source(
        "$status = \"open\"\nroot = Stack([Text(\"replacement\"), Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: $status, extra: 1}, {rows: [{title: \"default\"}]}, 7)\n",
    );
    assert_eq!(refresh_changed.revision, 6);
    assert_eq!(tool_calls(&refresh_changed).len(), 1);
    let schedules = refresh_schedules(&refresh_changed);
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0].interval_seconds(), 7.0);
    assert_eq!(schedules[0].generation(), 3);
    let _ = refresh_changed;

    // Changing a pristine state default changes the literal dependency value
    // and triggers a refetch.
    let dependency_changed = session.replace_source(
        "$status = \"closed\"\nroot = Stack([Text(\"replacement\"), Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: $status, extra: 1}, {rows: [{title: \"default\"}]})\n",
    );
    assert_eq!(dependency_changed.revision, 7);
    let calls = tool_calls(&dependency_changed);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].arguments().get("status"), Some(&string("closed")));
    let dependency_id = calls[0].request_id();
    session.dispatch(Command::ResolveTool {
        request_id: dependency_id,
        outcome: ToolOutcome::Success(error_row(b"Closed")),
    });

    // Removing the query disposes ephemeral state; re-adding starts fresh.
    let removed = session.replace_source("$status = \"closed\"\nroot = Stack([Text(\"gone\")])\n");
    assert_eq!(removed.revision, 9);
    assert!(removed.effects.is_empty());
    assert!(session.snapshot().query_statuses().is_empty());

    let readded = session.replace_source(
        "$status = \"closed\"\nroot = Stack([Text(\"back\"), Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"fresh\"}]})\n",
    );
    assert_eq!(readded.revision, 10);
    let calls = tool_calls(&readded);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].arguments().get("status"), Some(&string("closed")));
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("fresh")));
    let status = session.snapshot().query_status("tickets").expect("status");
    assert_eq!(status.generation(), 1);
    assert_eq!(status.latest_data(), None);
    assert!(status.loading());
    assert!(!status.refetching());
}

#[test]
fn streaming_previews_emit_no_query_effects_until_finish_promotes_ready() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let (mut session, open) = runtime.streaming();
    assert!(open.effects.is_empty());
    let pushed = session.push_source(
        "$status = \"open\"\nroot = Stack([statusField, Text(tickets.rows[0].title)])\nstatusField = Input(\"status\", \"Status\", $status)\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\n",
    );
    assert_eq!(pushed.mode, RuntimeMode::Streaming);
    assert!(pushed.effects.is_empty());
    assert!(pushed.events.is_empty());
    assert!(session.snapshot().query_statuses().is_empty());
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("default"))
    );

    let finished = session.finish_source();
    assert_eq!(finished.mode, RuntimeMode::Ready);
    assert_eq!(finished.revision, 2);
    let calls = tool_calls(&finished);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "listTickets");
    assert_eq!(calls[0].arguments().get("status"), Some(&string("open")));
    let status = session.snapshot().query_status("tickets").expect("status");
    assert!(status.loading());
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("default"))
    );

    // Reopening from persisted state starts fresh ephemeral query state and
    // reissues the fetch.
    let (mut reopened, reopened_open) =
        runtime.ready("root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: \"open\"}, {rows: [{title: \"default\"}]})\n", session.persisted_state());
    assert_eq!(reopened_open.revision, 0);
    assert_eq!(tool_calls(&reopened_open).len(), 1);
    let reopened_status = reopened.snapshot().query_status("tickets").expect("status");
    assert_eq!(reopened_status.latest_data(), None);
    assert!(reopened_status.loading());
    let _ = reopened.dispatch(Command::ResolveTool {
        request_id: tool_calls(&reopened_open)[0].request_id(),
        outcome: ToolOutcome::Success(error_row(b"Reopened")),
    });
}

#[test]
fn query_defaults_follow_state_and_set_actions_trigger_dependency_fetches() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "$status = \"open\"\nroot = Stack([go, Text(tickets.label)])\ngo = Button(\"Go\", Action([@Set($status, \"closed\"), @ToAssistant(\"changed\")]))\ntickets = Query(\"listTickets\", {status: $status}, {label: $status})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let first = tool_calls(&open);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].arguments().get("status"), Some(&string("open")));
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("open")));

    let triggered = session.dispatch(Command::TriggerAction {
        component: "root.children[0]".parse().expect("path"),
    });
    assert_eq!(triggered.revision, 1);
    let calls = tool_calls(&triggered);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].arguments().get("status"), Some(&string("closed")));
    assert_eq!(triggered.events.len(), 1);
    assert_eq!(
        triggered.events[0].form_state().get("$status"),
        Some(&string("closed"))
    );
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("closed"))
    );
    let status = session.snapshot().query_status("tickets").expect("status");
    assert!(status.loading());
    assert!(!status.refetching());
    assert_eq!(status.latest_data(), None);
}

#[test]
fn superseding_a_pending_fetch_before_first_success_discards_the_old_request() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "$status = \"open\"\nroot = Stack([statusField, Text(tickets.rows[0].title)])\nstatusField = Input(\"status\", \"Status\", $status)\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let first = tool_calls(&open)[0].request_id();
    let changed = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("path"),
        value: string("closed"),
    });
    assert_eq!(changed.revision, 1);
    let calls = tool_calls(&changed);
    assert_eq!(calls.len(), 1);
    let second = calls[0].request_id();
    assert_ne!(first, second);
    assert_eq!(calls[0].arguments().get("status"), Some(&string("closed")));
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("default"))
    );

    let before = session.snapshot().clone();
    let stale = session.dispatch(Command::ResolveTool {
        request_id: first,
        outcome: ToolOutcome::Success(error_row(b"Stale")),
    });
    assert_eq!(stale.revision, 1);
    assert!(stale.diagnostics.is_empty());
    assert!(stale.effects.is_empty());
    assert_eq!(session.snapshot(), &before);
    assert_eq!(
        text_at(&session, "root.children[1]"),
        Some(string("default"))
    );

    let current = session.dispatch(Command::ResolveTool {
        request_id: second,
        outcome: ToolOutcome::Success(error_row(b"Fresh")),
    });
    assert_eq!(current.revision, 2);
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("Fresh")));
}

#[test]
fn stale_query_generations_remain_silent_forever_across_repeated_supersession() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "$status = \"open\"\nroot = Stack([statusField, Text(tickets.rows[0].title)])\nstatusField = Input(\"status\", \"Status\", $status)\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let mut current = tool_calls(&open)[0].request_id();
    let mut revision = 0;

    for index in 0..32 {
        let value = format!("status-{index}");
        let changed = session.dispatch(Command::FieldChange {
            target: "root.children[0]".parse().expect("path"),
            value: string(&value),
        });
        revision += 1;
        assert_eq!(changed.revision, revision);
        let calls = tool_calls(&changed);
        assert_eq!(calls.len(), 1);
        let next = calls[0].request_id();
        assert_ne!(next, current);
        assert_eq!(calls[0].arguments().get("status"), Some(&string(&value)));

        let before_stale = session.snapshot().clone();
        for body in [b"Stale".as_slice(), b"Again".as_slice()] {
            let stale = session.dispatch(Command::ResolveTool {
                request_id: current,
                outcome: ToolOutcome::Success(error_row(body)),
            });
            assert_eq!(stale.revision, revision);
            assert!(stale.effects.is_empty());
            assert!(stale.events.is_empty());
            assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
            assert_eq!(session.snapshot(), &before_stale);
        }
        current = next;
    }

    // The surviving live request still resolves and updates state.
    let live = session.dispatch(Command::ResolveTool {
        request_id: current,
        outcome: ToolOutcome::Success(error_row(b"Fresh")),
    });
    assert_eq!(live.revision, revision + 1);
    assert!(live.diagnostics.is_empty(), "{:?}", live.diagnostics);
    assert!(live.effects.is_empty());
    assert!(live.events.is_empty());
    assert_eq!(text_at(&session, "root.children[1]"), Some(string("Fresh")));
}

#[test]
fn ready_open_query_evaluation_step_overflow_aborts_atomically_and_recovers() {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["get"]);
    config.limits = Limits::default().with_max_eval_steps(8);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");

    let (seed_session, _) = runtime.ready(
        "$kept = \"value\"\nroot = Stack([Text(\"seed\")])\n",
        PersistedMessageState::default(),
    );
    let persisted_before = seed_session.persisted_state();
    let (expected_session, _) = runtime.ready("root = Text(\"ok\")\n", persisted_before.clone());
    let expected_persisted = expected_session.persisted_state();

    let source = "root = Text(\"ok\")\nq = Query(\"get\", { marker: $partial, n: @Count(@Filter([1,2,3,4,5,6,7,8,9,10], \"\", \">\", 0)) })\n";
    let (mut session, open) = runtime.ready(source, persisted_before.clone());
    assert_eq!(open.mode, RuntimeMode::Ready);
    assert_eq!(open.revision, 0);
    assert!(open.effects.is_empty(), "{:?}", open.effects);
    assert!(open.events.is_empty(), "{:?}", open.events);
    assert!(
        open.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    assert!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        session.snapshot().diagnostics()
    );
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert!(session.snapshot().query_statuses().is_empty());
    assert_eq!(session.persisted_state(), expected_persisted);
    assert_eq!(session.snapshot().state().get("$partial"), None);

    let recovered =
        session.replace_source("$kept = \"value\"\nroot = Stack([Text(\"recovered\")])\n");
    assert_eq!(recovered.revision, 1);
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
        session.snapshot().state().get("$kept"),
        Some(&string("value"))
    );
}

#[test]
fn explicit_refresh_query_evaluation_step_overflow_aborts_atomically_and_recovers() {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["get"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");

    let expensive =
        "@Count(@Filter([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20], \"\", \">\", 0))";
    let source = format!(
        "$flag = false\nargs = {{ n: $flag ? {expensive} : 1 }}\nroot = Stack([go, Text(q.n + \"\")])\ngo = Button(\"Go\", Action([@Set($flag, true)]))\nq = Query(\"get\", args, {{n: 0}})\n"
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    let initial_calls = tool_calls(&open);
    assert_eq!(initial_calls.len(), 1);
    assert_eq!(initial_calls[0].arguments().get("n"), Some(&number(1.0)));

    let changed = session.dispatch(Command::TriggerAction {
        component: "root.children[0]".parse().expect("path"),
    });
    assert_eq!(changed.revision, 1);
    assert!(changed.diagnostics.is_empty(), "{:?}", changed.diagnostics);
    assert!(tool_calls(&changed).is_empty());
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(true))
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
    assert!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded")
    );
    assert_eq!(session.persisted_state(), persisted_before);

    // This request id was emitted by committed revision 0; clearing its
    // pending state on the abort must keep previously emitted ids silent
    // stale forever rather than becoming unknown diagnostics.
    let emitted_id = initial_calls[0].request_id();
    let before_abort_stale = session.snapshot().clone();
    for body in [b"Aborted".as_slice(), b"Again".as_slice()] {
        let stale = session.dispatch(Command::ResolveTool {
            request_id: emitted_id,
            outcome: ToolOutcome::Success(error_row(body)),
        });
        assert_eq!(stale.revision, 2);
        assert!(stale.effects.is_empty());
        assert!(stale.events.is_empty());
        assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
        assert_eq!(session.snapshot(), &before_abort_stale);
    }

    let recovered = session.replace_source("root = Stack([Text(\"recovered\")])\n");
    assert_eq!(recovered.revision, 3);
    assert!(
        recovered
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        recovered.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().root().is_some());
    let after_recovery = session.snapshot().clone();
    let still_stale = session.dispatch(Command::ResolveTool {
        request_id: emitted_id,
        outcome: ToolOutcome::Success(error_row(b"StillAborted")),
    });
    assert_eq!(still_stale.revision, 3);
    assert!(still_stale.effects.is_empty());
    assert!(still_stale.events.is_empty());
    assert!(
        still_stale.diagnostics.is_empty(),
        "{:?}",
        still_stale.diagnostics
    );
    assert_eq!(session.snapshot(), &after_recovery);
}

#[test]
fn query_sync_limit_abort_discards_issued_ids_as_unknown_while_emitted_ids_stay_stale() {
    let expensive =
        "@Count(@Filter([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20], \"\", \">\", 0))";
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["get"]);
    config.limits = Limits::default().with_max_eval_steps(60);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");

    let source = format!(
        "$n = 0\nroot = Stack([field, Text(q1.label), Text(q2.label), Text(q3.label)])\nfield = Input(\"n\", \"N\", $n)\nq1 = Query(\"get\", {{ n: $n, id: 1 }}, {{ label: \"a\" }})\nq2 = Query(\"get\", {{ n: $n, id: 2 }}, {{ label: \"b\" }})\nq3 = Query(\"get\", {{ n: $n == 0 ? 3 : {expensive} }}, {{ label: \"c\" }})\n"
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let emitted_calls = tool_calls(&open);
    assert_eq!(emitted_calls.len(), 3);
    let emitted_ids = [
        emitted_calls[0].request_id(),
        emitted_calls[1].request_id(),
        emitted_calls[2].request_id(),
    ];
    assert_eq!(
        emitted_ids,
        [
            query_request_id(1),
            query_request_id(2),
            query_request_id(3)
        ]
    );

    // The field change refetches q1 and q2 in synchronization order, issuing
    // their effects, then aborts when q3's arguments exceed the step limit.
    // Every effect from the aborted revision is suppressed, so the sequences
    // allocated for q1 and q2 were never visible to the host.
    let changed = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("path"),
        value: number(1.0),
    });
    assert_eq!(changed.revision, 1);
    assert!(changed.effects.is_empty(), "{:?}", changed.effects);
    assert!(changed.events.is_empty(), "{:?}", changed.events);
    assert!(
        changed
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        changed.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert!(session.snapshot().query_statuses().is_empty());

    let before_unknown = session.snapshot().clone();
    for aborted_id in [query_request_id(4), query_request_id(5)] {
        let unknown = session.dispatch(Command::ResolveTool {
            request_id: aborted_id,
            outcome: ToolOutcome::Success(Value::Object(object(vec![(
                "label",
                string("Aborted"),
            )]))),
        });
        assert_eq!(unknown.revision, 1);
        assert!(unknown.effects.is_empty());
        assert!(unknown.events.is_empty());
        assert_eq!(unknown.diagnostics.len(), 1, "{:?}", unknown.diagnostics);
        assert_eq!(
            unknown.diagnostics[0].source(),
            crabui::DiagnosticSource::Runtime
        );
        assert_eq!(unknown.diagnostics[0].code(), "runtime-error");
        assert_eq!(session.snapshot(), &before_unknown);
    }

    // Previously emitted ids remain silent stale forever across the abort.
    for emitted_id in emitted_ids {
        for body in [b"Stale".as_slice(), b"Again".as_slice()] {
            let stale = session.dispatch(Command::ResolveTool {
                request_id: emitted_id,
                outcome: ToolOutcome::Success(Value::Object(object(vec![(
                    "label",
                    string(std::str::from_utf8(body).expect("ascii")),
                )]))),
            });
            assert_eq!(stale.revision, 1);
            assert!(stale.effects.is_empty());
            assert!(stale.events.is_empty());
            assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
            assert_eq!(session.snapshot(), &before_unknown);
        }
    }

    // The committed high-watermark stayed at the last emitted sequence, so a
    // later successful fetch allocates a fresh sequence that cannot collide
    // with any host-visible emitted id and resolves normally.
    let recovered = session.replace_source(
        "root = Stack([Text(q.label)])\nq = Query(\"get\", { n: 9 }, { label: \"d\" })\n",
    );
    assert_eq!(recovered.revision, 2);
    assert!(
        recovered.diagnostics.is_empty(),
        "{:?}",
        recovered.diagnostics
    );
    let fresh_calls = tool_calls(&recovered);
    assert_eq!(fresh_calls.len(), 1);
    let fresh_id = fresh_calls[0].request_id();
    assert_eq!(fresh_id, query_request_id(4));
    assert!(emitted_ids.iter().all(|id| *id != fresh_id));

    let live = session.dispatch(Command::ResolveTool {
        request_id: fresh_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("label", string("Fresh"))]))),
    });
    assert_eq!(live.revision, 3);
    assert!(live.diagnostics.is_empty(), "{:?}", live.diagnostics);
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("Fresh")));
}

#[test]
fn post_sync_query_status_limit_abort_discards_issued_ids_as_unknown() {
    let expensive =
        "@Count(@Filter([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20], \"\", \">\", 0))";
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["get"]);
    config.limits = Limits::default().with_max_eval_steps(60);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");

    let source = format!(
        "$n = 0\nroot = Stack([field, Text(q1.label), Text(q2.label)])\nfield = Input(\"n\", \"N\", $n)\nq1 = Query(\"get\", {{ n: $n }}, {{ label: \"a\" }})\nq2 = Query(\"get\", {{ n: $n }}, {{ label: \"b\" }})\nq3 = Query(\"get\", {{ n: $n }}, {{ label: $n == 0 ? \"c\" : {expensive} }})\n"
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let emitted_calls = tool_calls(&open);
    assert_eq!(emitted_calls.len(), 3);
    let emitted_ids = [
        emitted_calls[0].request_id(),
        emitted_calls[1].request_id(),
        emitted_calls[2].request_id(),
    ];

    // Synchronization completes and issues all three refetch effects, then
    // evaluating q3's default data exceeds the step limit and aborts the
    // revision before any effect reaches the host.
    let changed = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("path"),
        value: number(1.0),
    });
    assert_eq!(changed.revision, 1);
    assert!(changed.effects.is_empty(), "{:?}", changed.effects);
    assert!(
        changed
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        changed.diagnostics
    );
    assert!(session.snapshot().query_statuses().is_empty());

    let before_unknown = session.snapshot().clone();
    for aborted_id in [
        query_request_id(4),
        query_request_id(5),
        query_request_id(6),
    ] {
        let unknown = session.dispatch(Command::ResolveTool {
            request_id: aborted_id,
            outcome: ToolOutcome::Success(Value::Object(object(vec![(
                "label",
                string("Aborted"),
            )]))),
        });
        assert_eq!(unknown.revision, 1);
        assert!(unknown.effects.is_empty());
        assert!(unknown.events.is_empty());
        assert_eq!(unknown.diagnostics.len(), 1, "{:?}", unknown.diagnostics);
        assert_eq!(
            unknown.diagnostics[0].source(),
            crabui::DiagnosticSource::Runtime
        );
        assert_eq!(unknown.diagnostics[0].code(), "runtime-error");
        assert_eq!(session.snapshot(), &before_unknown);
    }

    for emitted_id in emitted_ids {
        let stale = session.dispatch(Command::ResolveTool {
            request_id: emitted_id,
            outcome: ToolOutcome::Success(Value::Object(object(vec![("label", string("Stale"))]))),
        });
        assert_eq!(stale.revision, 1);
        assert!(stale.effects.is_empty());
        assert!(stale.events.is_empty());
        assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
        assert_eq!(session.snapshot(), &before_unknown);
    }

    let recovered = session.replace_source(
        "root = Stack([Text(q.label)])\nq = Query(\"get\", { n: 9 }, { label: \"d\" })\n",
    );
    assert_eq!(recovered.revision, 2);
    let fresh_calls = tool_calls(&recovered);
    assert_eq!(fresh_calls.len(), 1);
    let fresh_id = fresh_calls[0].request_id();
    assert_eq!(fresh_id, query_request_id(4));
    let live = session.dispatch(Command::ResolveTool {
        request_id: fresh_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("label", string("Fresh"))]))),
    });
    assert_eq!(live.revision, 3);
    assert!(live.diagnostics.is_empty(), "{:?}", live.diagnostics);
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("Fresh")));
}

#[test]
fn action_plan_query_step_id_in_aborted_revision_is_unknown_and_future_fetch_recovers() {
    let expensive =
        "@Count(@Filter([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20], \"\", \">\", 0))";
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["get"]);
    config.limits = Limits::default().with_max_eval_steps(60);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");

    let source = format!(
        "$flag = false\nroot = Stack([go, Text(q.label), Text($flag ? {expensive} : \"cheap\")])\ngo = Button(\"Go\", Action([@Set($flag, true), @Run(q), @ToAssistant(\"after\")]))\nq = Query(\"get\", {{ marker: $flag }}, {{ label: \"default\" }})\n"
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    let emitted_calls = tool_calls(&open);
    assert_eq!(emitted_calls.len(), 1);
    let emitted_id = emitted_calls[0].request_id();
    assert_eq!(emitted_id, query_request_id(1));

    // @Run(q) issues a refetch request inside the plan, then the later event
    // render exceeds the step limit and aborts the revision, suppressing the
    // request effect before it ever reaches the host.
    let triggered = session.dispatch(Command::TriggerAction {
        component: "root.children[0]".parse().expect("path"),
    });
    assert_eq!(triggered.revision, 1);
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
    assert!(session.snapshot().query_statuses().is_empty());

    let before_unknown = session.snapshot().clone();
    let aborted_id = query_request_id(2);
    let unknown = session.dispatch(Command::ResolveTool {
        request_id: aborted_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("label", string("Aborted"))]))),
    });
    assert_eq!(unknown.revision, 1);
    assert!(unknown.effects.is_empty());
    assert!(unknown.events.is_empty());
    assert_eq!(unknown.diagnostics.len(), 1, "{:?}", unknown.diagnostics);
    assert_eq!(
        unknown.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(unknown.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &before_unknown);

    let stale = session.dispatch(Command::ResolveTool {
        request_id: emitted_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("label", string("Stale"))]))),
    });
    assert_eq!(stale.revision, 1);
    assert!(stale.effects.is_empty());
    assert!(stale.events.is_empty());
    assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
    assert_eq!(session.snapshot(), &before_unknown);

    let recovered = session.replace_source(
        "root = Stack([Text(q.label)])\nq = Query(\"get\", { marker: 9 }, { label: \"d\" })\n",
    );
    assert_eq!(recovered.revision, 2);
    let fresh_calls = tool_calls(&recovered);
    assert_eq!(fresh_calls.len(), 1);
    let fresh_id = fresh_calls[0].request_id();
    assert_eq!(fresh_id, query_request_id(2));
    assert_ne!(fresh_id, emitted_id);
    let live = session.dispatch(Command::ResolveTool {
        request_id: fresh_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![("label", string("Fresh"))]))),
    });
    assert_eq!(live.revision, 3);
    assert!(live.diagnostics.is_empty(), "{:?}", live.diagnostics);
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("Fresh")));
}

#[test]
fn dependency_refetch_query_evaluation_step_overflow_aborts_atomically() {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["get"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");

    let expensive =
        "@Count(@Filter([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20], \"\", \">\", 0))";
    let source = format!(
        "$flag = false\nroot = Stack([field, Text(q.n + \"\")])\nfield = Input(\"flag\", \"Flag\", $flag)\nq = Query(\"get\", {{ n: $flag ? {expensive} : 1 }}, {{n: 0}})\n"
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    assert_eq!(tool_calls(&open).len(), 1);
    let persisted_before = session.persisted_state();

    let changed = session.dispatch(Command::FieldChange {
        target: "root.children[0]".parse().expect("path"),
        value: Value::Bool(true),
    });
    assert_eq!(changed.revision, 1);
    assert!(changed.effects.is_empty(), "{:?}", changed.effects);
    assert!(changed.events.is_empty(), "{:?}", changed.events);
    assert!(
        changed
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        changed.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert_eq!(session.persisted_state(), persisted_before);
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false))
    );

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
}

#[test]
fn run_query_action_evaluation_step_overflow_aborts_plan_atomically() {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["get"]);
    config.limits = Limits::default().with_max_eval_steps(40);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");

    let expensive =
        "@Count(@Filter([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20], \"\", \">\", 0))";
    let source = format!(
        "$flag = false\nargs = {{ n: $flag ? {expensive} : 1 }}\nroot = Stack([go, Text(q.n + \"\")])\ngo = Button(\"Go\", Action([@Set($flag, true), @Run(q), @ToAssistant(\"after\")]))\nq = Query(\"get\", args, {{n: 0}})\n"
    );
    let (mut session, open) = runtime.ready(&source, PersistedMessageState::default());
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    assert_eq!(tool_calls(&open).len(), 1);
    let before = session.snapshot().clone();
    let persisted_before = session.persisted_state();

    let triggered = session.dispatch(Command::TriggerAction {
        component: "root.children[0]".parse().expect("path"),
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
    assert_eq!(session.snapshot(), &before);
    assert_eq!(session.persisted_state(), persisted_before);
    assert_eq!(
        session.snapshot().state().get("$flag"),
        Some(&Value::Bool(false))
    );

    let recovered = session.replace_source("root = Stack([Text(\"recovered\")])\n");
    assert_eq!(recovered.revision, 1);
    assert!(session.snapshot().evaluated_tree().root().is_some());
}

#[test]
fn source_replacement_query_evaluation_step_overflow_aborts_atomically() {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["get"]);
    config.limits = Limits::default().with_max_eval_steps(8);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");

    let source = "$kept = \"value\"\nroot = Stack([Text(\"ok\")])\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let persisted_before = session.persisted_state();

    let expensive = "root = Text(\"ok\")\nq = Query(\"get\", { n: @Count(@Filter([1,2,3,4,5,6,7,8,9,10], \"\", \">\", 0)) })\n";
    let replaced = session.replace_source(expensive);
    assert_eq!(replaced.revision, 1);
    assert!(replaced.effects.is_empty(), "{:?}", replaced.effects);
    assert!(replaced.events.is_empty(), "{:?}", replaced.events);
    assert!(
        replaced
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        replaced.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert_eq!(session.persisted_state(), persisted_before);

    let edited = session.apply_edit("q = null\nroot = Stack([Text(\"recovered\")])\n");
    assert_eq!(edited.revision, 2);
    assert!(
        edited
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        edited.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().root().is_some());
    assert_eq!(
        session.snapshot().state().get("$kept"),
        Some(&string("value"))
    );
}

#[test]
fn streaming_finish_cumulative_evaluation_step_overflow_aborts_atomically_and_recovers() {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["get"]);
    config.limits = Limits::default().with_max_eval_steps(8);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");

    // Final evaluation of the streamed source consumes almost the whole step
    // budget (7 of 8 steps); starting its query needs one more step and then
    // overflows when its arguments are evaluated. Each phase alone would stay
    // under the limit, so the budget must span finish and the Ready commit.
    let source = "$kept = \"value\"\nroot = Stack([Text(\"ok\"), Text(\"hi\")])\nq = Query(\"get\", { marker: 1 })\n";
    let (mut session, _) = runtime.streaming();
    let pushed = session.push_source(source);
    assert_eq!(pushed.mode, RuntimeMode::Streaming);
    assert!(
        pushed
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        pushed.diagnostics
    );
    assert!(
        session.snapshot().evaluated_tree().root().is_some(),
        "streamed preview must evaluate within the step limit: {:?}",
        session.snapshot().diagnostics()
    );
    let persisted_before = session.persisted_state();
    assert!(persisted_before != PersistedMessageState::default());

    let finished = session.finish_source();
    assert_eq!(finished.mode, RuntimeMode::Ready);
    assert_eq!(finished.revision, pushed.revision + 1);
    assert!(finished.effects.is_empty(), "{:?}", finished.effects);
    assert!(finished.events.is_empty(), "{:?}", finished.events);
    assert!(
        finished
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        finished.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert!(session.snapshot().query_statuses().is_empty());
    assert_eq!(session.persisted_state(), persisted_before);

    let recovered =
        session.replace_source("$kept = \"value\"\nroot = Stack([Text(\"recovered\")])\n");
    assert_eq!(recovered.revision, finished.revision + 1);
    assert!(
        recovered
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"),
        "{:?}",
        recovered.diagnostics
    );
    assert!(recovered.effects.is_empty());
    assert!(recovered.events.is_empty());
    assert!(session.snapshot().evaluated_tree().root().is_some());
    assert_eq!(
        session.snapshot().state().get("$kept"),
        Some(&string("value"))
    );
}

#[test]
fn query_default_evaluation_step_overflow_aborts_atomically() {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["get"]);
    config.limits = Limits::default().with_max_eval_steps(8);
    let runtime = Runtime::new(load_validated_library(), config).expect("valid runtime");

    let source = "root = Text(\"ok\")\nq = Query(\"get\", {}, { n: @Count(@Filter([1,2,3,4,5,6,7,8,9,10], \"\", \">\", 0)) })\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(open.revision, 0);
    assert!(open.effects.is_empty(), "{:?}", open.effects);
    assert!(open.events.is_empty(), "{:?}", open.events);
    assert!(
        open.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "{:?}",
        open.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert!(session.snapshot().query_statuses().is_empty());

    let recovered = session.replace_source("root = Stack([Text(\"recovered\")])\n");
    assert_eq!(recovered.revision, 1);
    assert!(session.snapshot().evaluated_tree().root().is_some());
}

#[test]
fn query_expressions_auto_declare_undeclared_reads_into_state_and_persistence() {
    let runtime = runtime_with_tools(&["get"]);
    let source = r#"$keep = "kept"
root = Stack([setKeep, Text("ok")])
setKeep = Button("Set", Action([@Set($keep, "user")]))
qTool = Query($toolRead == null ? "get" : "get", {}, {})
qArgs = Query("get", { marker: $argsRead }, {})
qRefresh = Query("get", {}, {}, $refreshRead == null ? 5 : 5)
qDefaults = Query("get", {}, { value: $defaultRead })
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let auto_keys = ["$toolRead", "$argsRead", "$refreshRead", "$defaultRead"];
    for key in auto_keys {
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
    assert_eq!(
        session.snapshot().state().get("$keep"),
        Some(&string("kept"))
    );

    let persisted_after_open = session.persisted_state();
    let persisted_json = serde_json::to_string(&persisted_after_open).expect("serialize persisted");
    let restored: PersistedMessageState =
        serde_json::from_str(&persisted_json).expect("deserialize persisted");
    assert_eq!(restored, persisted_after_open);
    let declared_on_reopen = r#"$keep = "declared"
$toolRead = "tool"
$argsRead = "args"
$refreshRead = "refresh"
$defaultRead = "default"
root = Text("ok")
"#;
    let (reopened, _) = runtime.ready(declared_on_reopen, restored);
    for key in auto_keys {
        assert_eq!(
            reopened.snapshot().state().get(key),
            Some(&Value::Null),
            "persisted auto-declared {key} must survive reopen as loaded state"
        );
    }
    assert_eq!(
        reopened.snapshot().state().get("$keep"),
        Some(&string("kept"))
    );

    let set_keep = session.dispatch(Command::TriggerAction {
        component: "root.children[0]".parse().expect("path"),
    });
    assert_eq!(set_keep.revision, 1);
    assert!(
        set_keep.diagnostics.is_empty(),
        "{:?}",
        set_keep.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$keep"),
        Some(&string("user"))
    );
    let refreshed = session.dispatch(Command::Refresh {
        query: "qRefresh".to_owned(),
    });
    assert_eq!(refreshed.revision, 2);
    assert!(
        refreshed.diagnostics.is_empty(),
        "{:?}",
        refreshed.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$keep"),
        Some(&string("user")),
        "query evaluation merge must not lose existing user state"
    );
    for key in auto_keys {
        assert_eq!(
            session.snapshot().state().get(key),
            Some(&Value::Null),
            "refresh must not lose auto-declared {key}"
        );
    }

    let declared = session.replace_source(declared_on_reopen);
    assert!(
        declared.diagnostics.is_empty(),
        "{:?}",
        declared.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$keep"),
        Some(&string("user")),
        "non-pristine state must survive source replacement"
    );
    for (key, expected) in [
        ("$toolRead", "tool"),
        ("$argsRead", "args"),
        ("$refreshRead", "refresh"),
        ("$defaultRead", "default"),
    ] {
        assert_eq!(
            session.snapshot().state().get(key),
            Some(&string(expected)),
            "auto-declared {key} must stay pristine so a later declaration applies"
        );
    }
}

#[test]
fn snapshot_query_diagnostics_are_ordered_by_path_then_code() {
    let runtime = runtime_with_tools(&["listTickets"]);
    // Source order puts the tool-not-found query before the runtime-error query;
    // equal source stage and path must tie-break by diagnostic code.
    let source = "root = Stack([Text(\"ok\")])\nmissing = Query(\"listtickets\", {}, {})\nmachine = Query(5, {}, {})\n";
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(open.diagnostics, session.snapshot().diagnostics());
    let projected: Vec<_> = session
        .snapshot()
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.source(),
                diagnostic.code(),
                diagnostic.statement_id(),
            )
        })
        .collect();
    assert_eq!(
        projected,
        [
            (
                crabui::DiagnosticSource::Query,
                "runtime-error",
                Some("machine")
            ),
            (
                crabui::DiagnosticSource::Query,
                "tool-not-found",
                Some("missing")
            ),
        ]
    );
    assert_eq!(
        session
            .snapshot()
            .query_status("missing")
            .expect("missing status")
            .errors()[0]
            .code(),
        "tool-not-found"
    );
    assert_eq!(
        session
            .snapshot()
            .query_status("machine")
            .expect("machine status")
            .errors()[0]
            .code(),
        "runtime-error"
    );
}

#[test]
fn unresolved_repeated_refreshes_keep_old_stale_ids_silent_without_eviction() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {}, {rows: [{title: \"default\"}]})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert_eq!(open.diagnostics.len(), 0);
    let mut requests = vec![tool_calls(&open)[0].request_id()];
    let persisted_before = session.persisted_state();

    // Leave every request unresolved while repeatedly superseding the live
    // generation. Query-stale detection must not depend on a fixed per-id
    // retention window, so this must stay memory-bounded and leave visible
    // state untouched.
    let cycles = 256usize;
    for cycle in 0..cycles {
        let refreshed = session.dispatch(Command::Refresh {
            query: "tickets".to_owned(),
        });
        assert_eq!(refreshed.revision, cycle as u64 + 1);
        assert!(
            refreshed.diagnostics.is_empty(),
            "{:?}",
            refreshed.diagnostics
        );
        assert!(refreshed.events.is_empty(), "{:?}", refreshed.events);
        let calls = tool_calls(&refreshed);
        assert_eq!(calls.len(), 1);
        requests.push(calls[0].request_id());
        assert_eq!(
            text_at(&session, "root.children[0]"),
            Some(string("default"))
        );
        assert_eq!(session.persisted_state(), persisted_before);
    }
    let final_revision = cycles as u64;
    let status = session.snapshot().query_status("tickets").expect("status");
    assert!(status.loading());
    assert_eq!(status.generation(), cycles as u64 + 1);
    assert_eq!(status.latest_data(), None);

    let before = session.snapshot().clone();

    // Ids from many generations ago, including ids more than 64 supersessions
    // old, are silent stale discards forever.
    for old_id in [requests[0], requests[cycles / 2]] {
        for body in [b"Old".as_slice(), b"Again".as_slice()] {
            let stale = session.dispatch(Command::ResolveTool {
                request_id: old_id,
                outcome: ToolOutcome::Success(error_row(body)),
            });
            assert_eq!(stale.revision, final_revision);
            assert!(stale.effects.is_empty());
            assert!(stale.events.is_empty());
            assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
            assert_eq!(session.snapshot(), &before);
        }
    }

    // A recently superseded id is also a silent stale discard forever.
    let recent = requests[requests.len() - 2];
    for body in [b"Stale".as_slice(), b"Again".as_slice()] {
        let stale = session.dispatch(Command::ResolveTool {
            request_id: recent,
            outcome: ToolOutcome::Success(error_row(body)),
        });
        assert_eq!(stale.revision, final_revision);
        assert!(stale.effects.is_empty());
        assert!(stale.events.is_empty());
        assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
        assert_eq!(session.snapshot(), &before);
    }

    // The surviving live request still resolves and updates state normally.
    let live_id = *requests.last().expect("live request");
    let live = session.dispatch(Command::ResolveTool {
        request_id: live_id,
        outcome: ToolOutcome::Success(error_row(b"Fresh")),
    });
    assert_eq!(live.revision, final_revision + 1);
    assert!(live.diagnostics.is_empty(), "{:?}", live.diagnostics);
    assert!(live.effects.is_empty());
    assert!(live.events.is_empty());
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("Fresh")));
    assert_eq!(session.persisted_state(), persisted_before);

    // Re-resolving the live generation after it already resolved is an
    // unknown/already-resolved diagnostic no-op, not a silent stale discard.
    let after_live = session.snapshot().clone();
    let repeated_live = session.dispatch(Command::ResolveTool {
        request_id: live_id,
        outcome: ToolOutcome::Success(error_row(b"Again")),
    });
    assert_eq!(repeated_live.revision, final_revision + 1);
    assert!(repeated_live.effects.is_empty());
    assert!(repeated_live.events.is_empty());
    assert_eq!(repeated_live.diagnostics.len(), 1);
    assert_eq!(
        repeated_live.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(repeated_live.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &after_live);
    assert_eq!(session.persisted_state(), persisted_before);
}

#[test]
fn retired_query_issued_ids_stay_stale_while_future_and_old_encoding_ids_are_unknown() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {}, {rows: [{title: \"default\"}]})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let issued_id = tool_calls(&open)[0].request_id();
    assert_eq!(issued_id, query_request_id(1));

    let removed = session.replace_source("root = Stack([Text(\"gone\")])\n");
    let after_removed = session.snapshot().clone();

    // Never-issued future sequences and old encoding-shaped values are forged
    // ids, not stale requests, even after their serial is retired.
    for forged_id in [query_request_id(2), old_encoding_query_request_id(1, 2)] {
        let forged = session.dispatch(Command::ResolveTool {
            request_id: forged_id,
            outcome: ToolOutcome::Success(error_row(b"ForgedRetired")),
        });
        assert_eq!(forged.revision, removed.revision);
        assert!(forged.effects.is_empty());
        assert!(forged.events.is_empty());
        assert_eq!(forged.diagnostics.len(), 1);
        assert_eq!(
            forged.diagnostics[0].source(),
            crabui::DiagnosticSource::Runtime
        );
        assert_eq!(forged.diagnostics[0].code(), "runtime-error");
        assert_eq!(session.snapshot(), &after_removed);
    }

    // The sequence that was actually issued stays a silent stale discard
    // forever after the query is removed.
    for body in [b"StaleRetired".as_slice(), b"Again".as_slice()] {
        let stale = session.dispatch(Command::ResolveTool {
            request_id: issued_id,
            outcome: ToolOutcome::Success(error_row(body)),
        });
        assert_eq!(stale.revision, removed.revision);
        assert!(stale.effects.is_empty());
        assert!(stale.events.is_empty());
        assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
        assert_eq!(session.snapshot(), &after_removed);
    }

    // Re-adding the query allocates a fresh sequence and a new live request.
    let readded = session.replace_source(source);
    let fresh_id = tool_calls(&readded)[0].request_id();
    assert_eq!(fresh_id, query_request_id(2));
    let after_readd = session.snapshot().clone();

    // Future sequences and old encoding-like values remain diagnostic no-ops.
    for forged_id in [
        query_request_id(3),
        old_encoding_query_request_id(1, 2),
        old_encoding_query_request_id(2, 2),
    ] {
        let forged = session.dispatch(Command::ResolveTool {
            request_id: forged_id,
            outcome: ToolOutcome::Success(error_row(b"ForgedFuture")),
        });
        assert_eq!(forged.revision, readded.revision);
        assert!(forged.effects.is_empty());
        assert!(forged.events.is_empty());
        assert_eq!(forged.diagnostics.len(), 1);
        assert_eq!(
            forged.diagnostics[0].source(),
            crabui::DiagnosticSource::Runtime
        );
        assert_eq!(forged.diagnostics[0].code(), "runtime-error");
        assert_eq!(session.snapshot(), &after_readd);
    }

    // The retired issued sequence is still silent stale.
    let stale_after_readd = session.dispatch(Command::ResolveTool {
        request_id: issued_id,
        outcome: ToolOutcome::Success(error_row(b"StaleReadded")),
    });
    assert_eq!(stale_after_readd.revision, readded.revision);
    assert!(stale_after_readd.effects.is_empty());
    assert!(stale_after_readd.events.is_empty());
    assert!(
        stale_after_readd.diagnostics.is_empty(),
        "{:?}",
        stale_after_readd.diagnostics
    );
    assert_eq!(session.snapshot(), &after_readd);

    let live = session.dispatch(Command::ResolveTool {
        request_id: fresh_id,
        outcome: ToolOutcome::Success(error_row(b"Fresh")),
    });
    assert_eq!(live.revision, readded.revision + 1);
    assert!(live.diagnostics.is_empty(), "{:?}", live.diagnostics);
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("Fresh")));
}

#[test]
fn removed_or_replaced_query_ids_remain_stale_and_forged_ids_stay_diagnostic() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {}, {rows: [{title: \"default\"}]})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let initial_id = tool_calls(&open)[0].request_id();

    // Replacing the query definition supersedes the initial generation.
    let replaced = session.replace_source(
        "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {extra: 1}, {rows: [{title: \"default\"}]})\n",
    );
    let replaced_id = tool_calls(&replaced)[0].request_id();
    assert_ne!(initial_id, replaced_id);
    let after_replace = session.snapshot().clone();
    let stale = session.dispatch(Command::ResolveTool {
        request_id: initial_id,
        outcome: ToolOutcome::Success(error_row(b"StaleReplaced")),
    });
    assert_eq!(stale.revision, replaced.revision);
    assert!(stale.effects.is_empty());
    assert!(stale.events.is_empty());
    assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
    assert_eq!(session.snapshot(), &after_replace);

    // Removing the query retires its state; its pending request stays stale.
    let removed = session.replace_source("root = Stack([Text(\"gone\")])\n");
    assert!(removed.effects.is_empty());
    let after_removed = session.snapshot().clone();
    for old_id in [initial_id, replaced_id] {
        for body in [b"StaleRemoved".as_slice(), b"Again".as_slice()] {
            let stale = session.dispatch(Command::ResolveTool {
                request_id: old_id,
                outcome: ToolOutcome::Success(error_row(body)),
            });
            assert_eq!(stale.revision, removed.revision);
            assert!(stale.effects.is_empty());
            assert!(stale.events.is_empty());
            assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
            assert_eq!(session.snapshot(), &after_removed);
        }
    }

    // Re-adding the same query name allocates a fresh state; every earlier
    // id stays stale while the new live request resolves normally.
    let readded = session.replace_source(
        "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {}, {rows: [{title: \"fresh\"}]})\n",
    );
    let fresh_id = tool_calls(&readded)[0].request_id();
    assert_ne!(fresh_id, initial_id);
    assert_ne!(fresh_id, replaced_id);
    let after_readd = session.snapshot().clone();
    for old_id in [initial_id, replaced_id] {
        let stale = session.dispatch(Command::ResolveTool {
            request_id: old_id,
            outcome: ToolOutcome::Success(error_row(b"StaleReadded")),
        });
        assert_eq!(stale.revision, readded.revision);
        assert!(stale.effects.is_empty());
        assert!(stale.events.is_empty());
        assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
        assert_eq!(session.snapshot(), &after_readd);
    }

    // Unknown, forged, and future request ids take the diagnostic no-op path.
    for forged_id in [
        RequestId::new(999),
        RequestId::new(1 << 63),
        RequestId::new(u64::MAX),
        query_request_id(4),
        old_encoding_query_request_id(1, 2),
        old_encoding_query_request_id(2, 2),
    ] {
        let unknown = session.dispatch(Command::ResolveTool {
            request_id: forged_id,
            outcome: ToolOutcome::Success(error_row(b"Forged")),
        });
        assert_eq!(unknown.revision, readded.revision);
        assert!(unknown.effects.is_empty());
        assert!(unknown.events.is_empty());
        assert_eq!(unknown.diagnostics.len(), 1);
        assert_eq!(
            unknown.diagnostics[0].source(),
            crabui::DiagnosticSource::Runtime
        );
        assert_eq!(unknown.diagnostics[0].code(), "runtime-error");
        assert_eq!(session.snapshot(), &after_readd);
    }

    let live = session.dispatch(Command::ResolveTool {
        request_id: fresh_id,
        outcome: ToolOutcome::Success(error_row(b"Fresh")),
    });
    assert_eq!(live.revision, readded.revision + 1);
    assert!(live.diagnostics.is_empty(), "{:?}", live.diagnostics);
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("Fresh")));
}

#[test]
fn resolved_query_id_becomes_stale_silent_after_refetch_while_repeat_is_diagnostic() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {}, {rows: [{title: \"default\"}]})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let first = tool_calls(&open)[0].request_id();

    let resolved = session.dispatch(Command::ResolveTool {
        request_id: first,
        outcome: ToolOutcome::Success(error_row(b"One")),
    });
    assert_eq!(resolved.revision, 1);
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("One")));

    // Re-resolving the live resolved id is a diagnostic no-op.
    let after_resolved = session.snapshot().clone();
    let repeated = session.dispatch(Command::ResolveTool {
        request_id: first,
        outcome: ToolOutcome::Success(error_row(b"Again")),
    });
    assert_eq!(repeated.revision, 1);
    assert!(repeated.effects.is_empty());
    assert!(repeated.events.is_empty());
    assert_eq!(repeated.diagnostics.len(), 1);
    assert_eq!(
        repeated.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(repeated.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &after_resolved);

    // A refetch supersedes the resolved identity; the old id becomes a
    // silent stale discard even though that state was resolved before.
    let refreshed = session.dispatch(Command::Refresh {
        query: "tickets".to_owned(),
    });
    assert_eq!(refreshed.revision, 2);
    let second = tool_calls(&refreshed)[0].request_id();
    assert_ne!(second, first);
    let after_refresh = session.snapshot().clone();
    for body in [b"Stale".as_slice(), b"Again".as_slice()] {
        let stale = session.dispatch(Command::ResolveTool {
            request_id: first,
            outcome: ToolOutcome::Success(error_row(body)),
        });
        assert_eq!(stale.revision, 2);
        assert!(stale.effects.is_empty());
        assert!(stale.events.is_empty());
        assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
        assert_eq!(session.snapshot(), &after_refresh);
    }

    let current = session.dispatch(Command::ResolveTool {
        request_id: second,
        outcome: ToolOutcome::Success(error_row(b"Two")),
    });
    assert_eq!(current.revision, 3);
    assert!(current.diagnostics.is_empty(), "{:?}", current.diagnostics);
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("Two")));

    let after_current = session.snapshot().clone();
    let repeated_current = session.dispatch(Command::ResolveTool {
        request_id: second,
        outcome: ToolOutcome::Success(error_row(b"Again")),
    });
    assert_eq!(repeated_current.revision, 3);
    assert!(repeated_current.effects.is_empty());
    assert!(repeated_current.events.is_empty());
    assert_eq!(repeated_current.diagnostics.len(), 1);
    assert_eq!(repeated_current.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &after_current);
}

#[test]
fn repeated_replace_source_cycles_keep_retired_query_ids_stale_without_unbounded_state() {
    // Query identity classification is encoded in dense per-fetch sequences
    // plus live runtime state only, so thousands of add/edit/remove cycles
    // cannot accumulate retired-request bookkeeping. This public-seam stress
    // test verifies retired issued ids stay silent stale forever while never
    // issued ids stay diagnostic no-ops.
    let runtime = runtime_with_tools(&["listTickets", "fetchStats"]);
    let empty = "root = Stack([Text(\"idle\")])\n";
    let added = "root = Stack([Text(tickets.rows[0].title), Text(stats.count + \"\")])\ntickets = Query(\"listTickets\", {}, {rows: [{title: \"default\"}]})\nstats = Query(\"fetchStats\", {}, {count: 0})\n";
    let edited = "root = Stack([Text(tickets.rows[0].title), Text(stats.count + \"\")])\ntickets = Query(\"listTickets\", {extra: 1}, {rows: [{title: \"default\"}]})\nstats = Query(\"fetchStats\", {}, {count: 0})\n";

    let (mut session, _) = runtime.ready(empty, PersistedMessageState::default());
    // 512 cycles with two queries each remove 1024 query states.
    const CYCLES: usize = 512;
    let mut retired_ids = Vec::with_capacity(CYCLES * 3);
    let mut max_sequence = 0u64;
    let sequence_mask = (1u64 << 63) - 1;
    let mut record_sequence = |request_id: RequestId| -> u64 {
        let sequence = request_id.as_u64() & sequence_mask;
        max_sequence = max_sequence.max(sequence);
        sequence
    };

    for cycle in 0..CYCLES {
        let added_outcome = session.replace_source(added);
        let added_calls = tool_calls(&added_outcome);
        assert_eq!(added_calls.len(), 2, "cycle {cycle}");
        for call in &added_calls {
            assert!(record_sequence(call.request_id()) > 0);
            retired_ids.push(call.request_id());
        }

        // Resolve one live query so both pending and resolved ids are retired
        // by the edit/removal below.
        let resolved = session.dispatch(Command::ResolveTool {
            request_id: added_calls[0].request_id(),
            outcome: ToolOutcome::Success(error_row(b"Loaded")),
        });
        assert!(
            resolved.diagnostics.is_empty(),
            "cycle {cycle}: {:?}",
            resolved.diagnostics
        );

        let edited_outcome = session.replace_source(edited);
        let edited_calls = tool_calls(&edited_outcome);
        assert_eq!(edited_calls.len(), 1, "cycle {cycle}");
        assert!(record_sequence(edited_calls[0].request_id()) > 0);
        retired_ids.push(edited_calls[0].request_id());

        let removed = session.replace_source(empty);
        assert!(
            removed.effects.is_empty(),
            "cycle {cycle}: {:?}",
            removed.effects
        );
        assert!(removed.diagnostics.is_empty(), "cycle {cycle}");
        assert!(session.snapshot().query_statuses().is_empty());
    }

    assert_eq!(retired_ids.len(), CYCLES * 3);
    let unique_count = retired_ids
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    assert_eq!(unique_count, retired_ids.len());
    assert_eq!(
        max_sequence,
        u64::try_from(retired_ids.len()).expect("fits")
    );

    let after_cycles = session.snapshot().clone();
    let sampled: Vec<RequestId> = retired_ids
        .iter()
        .enumerate()
        .filter(|(index, _)| *index == 0 || *index == retired_ids.len() - 1 || index % 173 == 0)
        .map(|(_, request_id)| *request_id)
        .collect();
    for request_id in &sampled {
        for body in [b"Retired".as_slice(), b"Again".as_slice()] {
            let stale = session.dispatch(Command::ResolveTool {
                request_id: *request_id,
                outcome: ToolOutcome::Success(error_row(body)),
            });
            assert_eq!(stale.revision, CYCLES as u64 * 4);
            assert!(stale.effects.is_empty());
            assert!(stale.events.is_empty());
            assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
            assert_eq!(session.snapshot(), &after_cycles);
        }
    }

    // Never-issued future sequences and old encoding-shaped values remain
    // diagnostic no-ops after all the churn.
    let forged_ids = [
        RequestId::new((1u64 << 63) | (max_sequence + 1)),
        old_encoding_query_request_id(1, 2),
        RequestId::new(0),
        RequestId::new(1 << 63),
    ];
    for forged_id in forged_ids {
        let forged = session.dispatch(Command::ResolveTool {
            request_id: forged_id,
            outcome: ToolOutcome::Success(error_row(b"Forged")),
        });
        assert_eq!(forged.revision, CYCLES as u64 * 4);
        assert!(forged.effects.is_empty());
        assert!(forged.events.is_empty());
        assert_eq!(forged.diagnostics.len(), 1);
        assert_eq!(
            forged.diagnostics[0].source(),
            crabui::DiagnosticSource::Runtime
        );
        assert_eq!(forged.diagnostics[0].code(), "runtime-error");
        assert_eq!(session.snapshot(), &after_cycles);
    }

    // Re-adding after a thousand-plus removals still allocates fresh live ids
    // while every retired id stays silently stale.
    let readded = session.replace_source(added);
    let fresh_calls = tool_calls(&readded);
    assert_eq!(fresh_calls.len(), 2);
    assert_ne!(fresh_calls[0].request_id(), fresh_calls[1].request_id());
    let after_readd = session.snapshot().clone();
    for request_id in &sampled {
        let stale = session.dispatch(Command::ResolveTool {
            request_id: *request_id,
            outcome: ToolOutcome::Success(error_row(b"StillRetired")),
        });
        assert_eq!(stale.revision, CYCLES as u64 * 4 + 1);
        assert!(stale.effects.is_empty());
        assert!(stale.events.is_empty());
        assert!(stale.diagnostics.is_empty(), "{:?}", stale.diagnostics);
        assert_eq!(session.snapshot(), &after_readd);
    }
    let future_after_readd = RequestId::new((1u64 << 63) | (max_sequence + 3));
    let forged_future = session.dispatch(Command::ResolveTool {
        request_id: future_after_readd,
        outcome: ToolOutcome::Success(error_row(b"ForgedFuture")),
    });
    assert_eq!(forged_future.revision, CYCLES as u64 * 4 + 1);
    assert_eq!(forged_future.diagnostics.len(), 1);
    assert_eq!(forged_future.diagnostics[0].code(), "runtime-error");
    assert_eq!(session.snapshot(), &after_readd);

    let live = session.dispatch(Command::ResolveTool {
        request_id: fresh_calls[0].request_id(),
        outcome: ToolOutcome::Success(error_row(b"Fresh")),
    });
    assert_eq!(live.revision, CYCLES as u64 * 4 + 2);
    assert!(live.diagnostics.is_empty(), "{:?}", live.diagnostics);
    assert_eq!(text_at(&session, "root.children[0]"), Some(string("Fresh")));
}
