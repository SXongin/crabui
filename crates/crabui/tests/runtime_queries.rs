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
