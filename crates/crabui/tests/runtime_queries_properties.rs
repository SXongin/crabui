//! Deterministic property tests for Query lifecycle invariants.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    Command, HostEffect, Object, PersistedMessageState, RequestId, Runtime, RuntimeConfig,
    RuntimeMode, RuntimeProfile, ToolCatalog, ToolError, ToolOutcome, ToolRequest, Value,
};
use proptest::prelude::*;

fn runtime_with_tools(tools: &[&str]) -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(tools.iter().copied());
    Runtime::new(load_validated_library(), config).expect("valid runtime")
}

fn object(entries: Vec<(&str, Value)>) -> Object {
    let mut object = Object::new();
    for (key, value) in entries {
        object.insert(key, value);
    }
    object
}

fn rows(title: &str) -> Value {
    Value::Object(object(vec![(
        "rows",
        Value::Array(vec![Value::Object(object(vec![(
            "title",
            Value::String(title.to_owned()),
        )]))]),
    )]))
}

fn first_request(outcome: &crabui::RuntimeOutcome) -> Option<RequestId> {
    outcome.effects.iter().find_map(|effect| match effect {
        HostEffect::ToolCall(ToolRequest { request_id, .. }) => Some(*request_id),
        HostEffect::Refresh(_) => None,
    })
}

proptest! {
    #[test]
    fn arbitrary_query_command_sequences_are_total_deterministic_and_monotonic(
        ops in proptest::collection::vec((0u8..5, "[a-zA-Z0-9 ]{0,8}", 0u8..3), 0..10),
    ) {
        let runtime = runtime_with_tools(&["listTickets"]);
        let source = "$status = \"open\"\nroot = Stack([statusField, go, Text(tickets.rows[0].title)])\nstatusField = Input(\"status\", \"Status\", $status)\ngo = Button(\"Go\", Action([@Run(tickets), @ToAssistant(\"done\")]))\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\n";
        let (mut first, first_open) = runtime.ready(source, PersistedMessageState::default());
        let (mut second, second_open) = runtime.ready(source, PersistedMessageState::default());
        prop_assert_eq!(&first_open, &second_open);
        let initial_request = first_request(&first_open);
        let mut last_request = initial_request;

        for (kind, text, outcome_kind) in ops {
            let command = match kind {
                0 => Command::FieldChange {
                    target: "root.children[0]".parse().expect("path"),
                    value: Value::String(text.clone()),
                },
                1 => Command::TriggerAction {
                    component: "root.children[1]".parse().expect("path"),
                },
                2 => Command::ResolveTool {
                    request_id: last_request.unwrap_or_else(|| RequestId::new(997)),
                    outcome: match outcome_kind {
                        0 => ToolOutcome::Success(rows(&text)),
                        _ => ToolOutcome::Error(ToolError::new(text.clone())),
                    },
                },
                3 => Command::Refresh { query: text.clone() },
                _ => Command::ResolveTool {
                    request_id: initial_request.unwrap_or_else(|| RequestId::new(1)),
                    outcome: ToolOutcome::Success(Value::Null),
                },
            };
            let before = first.snapshot().revision();
            let first_outcome = first.dispatch(command.clone());
            let second_outcome = second.dispatch(command);
            prop_assert_eq!(&first_outcome, &second_outcome);
            prop_assert_eq!(first.snapshot(), second.snapshot());
            prop_assert_eq!(first_outcome.mode, RuntimeMode::Ready);
            prop_assert!(first_outcome.revision == before || first_outcome.revision == before + 1);
            prop_assert_eq!(first.snapshot().revision(), first_outcome.revision);
            prop_assert_eq!(first.snapshot().mode(), RuntimeMode::Ready);
            if let Some(request_id) = first_request(&first_outcome) {
                prop_assert_ne!(request_id, RequestId::new(0));
                last_request = Some(request_id);
            } else if kind == 2 {
                last_request = None;
            }
        }
    }

    #[test]
    fn streaming_query_chunks_never_emit_effects_or_events(
        cuts in proptest::collection::vec(0usize..90, 0..8),
    ) {
        let runtime = runtime_with_tools(&["listTickets"]);
        let source = "$status = \"open\"\nroot = Stack([Text(\"preview\"), Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\n";
        let mut offsets: Vec<usize> = cuts
            .into_iter()
            .map(|cut| cut.min(source.len()))
            .collect();
        offsets.sort_unstable();
        let (mut session, open) = runtime.streaming();
        prop_assert!(open.effects.is_empty());
        prop_assert!(open.events.is_empty());
        let mut start = 0usize;
        for end in offsets.into_iter().chain(std::iter::once(source.len())) {
            if end < start {
                continue;
            }
            let outcome = session.push_source(&source[start..end]);
            prop_assert_eq!(outcome.mode, RuntimeMode::Streaming);
            prop_assert!(outcome.effects.is_empty());
            prop_assert!(outcome.events.is_empty());
            prop_assert!(session.snapshot().query_statuses().is_empty());
            start = end;
        }
        let finished = session.finish_source();
        prop_assert_eq!(finished.mode, RuntimeMode::Ready);
        prop_assert!(finished.events.is_empty());
        prop_assert_eq!(
            finished
                .effects
                .iter()
                .filter(|effect| matches!(effect, HostEffect::ToolCall(_)))
                .count(),
            1
        );
        prop_assert_eq!(session.snapshot().query_statuses().len(), 1);
    }
}
