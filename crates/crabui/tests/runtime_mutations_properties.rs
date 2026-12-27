//! Deterministic property tests for Mutation lifecycle invariants.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    Command, HostEffect, InstancePath, MutationState, Object, PersistedMessageState, RequestId,
    Runtime, RuntimeConfig, RuntimeMode, RuntimeProfile, ToolCatalog, ToolError, ToolOutcome,
    ToolRequest, Value,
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

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn first_request(outcome: &crabui::RuntimeOutcome) -> Option<RequestId> {
    outcome.effects.iter().find_map(|effect| match effect {
        HostEffect::ToolCall(ToolRequest { request_id, .. }) => Some(*request_id),
        HostEffect::Refresh(_) => None,
    })
}

const SOURCE: &str = r#"$title = "a"
$note = "init"
root = Stack([field, send, other, statusText])
field = Input("title", "Title", $title)
send = Button("Send", Action([@Run(save), @Set($note, "saved"), @ToAssistant("done")]))
other = Button("Other", Action([@Set($note, "other")]))
statusText = Text(save.status)
save = Mutation("save", {title: $title})
"#;

fn path(value: &str) -> InstancePath {
    value.parse().expect("valid instance path")
}

proptest! {
    #[test]
    fn arbitrary_mutation_command_sequences_are_total_deterministic_and_monotonic(
        ops in proptest::collection::vec((0u8..7, "[a-zA-Z0-9 ]{0,8}", 0u8..2), 0..12),
    ) {
        let runtime = runtime_with_tools(&["save"]);
        let (mut first, first_open) = runtime.ready(SOURCE, PersistedMessageState::default());
        let (mut second, second_open) = runtime.ready(SOURCE, PersistedMessageState::default());
        prop_assert_eq!(&first_open, &second_open);
        let mut last_request = first_request(&first_open);

        for (kind, text, outcome_kind) in ops {
            let request_id = last_request.unwrap_or_else(|| RequestId::new(997));
            let command = match kind {
                0 => Command::TriggerAction {
                    component: path("root.children[1]"),
                },
                1 => Command::ResolveTool {
                    request_id,
                    outcome: ToolOutcome::Success(Value::Object(object(vec![(
                        "ok",
                        string(&text),
                    )]))),
                },
                2 => Command::ResolveTool {
                    request_id,
                    outcome: ToolOutcome::Error(if outcome_kind == 0 {
                        ToolError::new(text.clone())
                    } else {
                        ToolError::new(text.clone()).with_code("mcp-error")
                    }),
                },
                3 => Command::FieldChange {
                    target: path("root.children[0]"),
                    value: string(&text),
                },
                4 => Command::TriggerAction {
                    component: path("root.children[2]"),
                },
                5 => Command::ResolveTool {
                    request_id: RequestId::new(997),
                    outcome: ToolOutcome::Success(Value::Null),
                },
                _ => Command::Refresh {
                    query: text.clone(),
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
            if matches!(kind, 1 | 2) && last_request == Some(request_id) {
                last_request = None;
            }
            if let Some(request_id) = first_request(&first_outcome) {
                prop_assert_ne!(request_id, RequestId::new(0));
                last_request = Some(request_id);
            }
            for effect in &first_outcome.effects {
                if let HostEffect::ToolCall(request) = effect {
                    prop_assert_eq!(request.tool(), "save");
                }
            }
        }
    }

    #[test]
    fn persisted_state_round_trip_after_mutation_success_reopens_idle(
        payload in "[a-zA-Z0-9 ]{0,10}",
    ) {
        let runtime = runtime_with_tools(&["save"]);
        let (mut session, open) = runtime.ready(SOURCE, PersistedMessageState::default());
        prop_assert!(open.effects.is_empty());
        let triggered = session.dispatch(Command::TriggerAction {
            component: path("root.children[1]"),
        });
        prop_assert_eq!(triggered.revision, 1);
        let request_id = first_request(&triggered).expect("mutation tool call");
        let resolved = session.dispatch(Command::ResolveTool {
            request_id,
            outcome: ToolOutcome::Success(Value::Object(object(vec![(
                "ok",
                string(&payload),
            )]))),
        });
        prop_assert_eq!(resolved.revision, 2);
        prop_assert_eq!(
            session.snapshot().mutation_status("save").expect("status").status(),
            MutationState::Success
        );

        let persisted = session.persisted_state();
        let json = serde_json::to_string(&persisted).expect("serialize persisted state");
        let restored: PersistedMessageState =
            serde_json::from_str(&json).expect("deserialize persisted state");
        prop_assert_eq!(&restored, &persisted);

        let (reopened, reopened_open) = runtime.ready(SOURCE, restored);
        prop_assert_eq!(reopened_open.revision, 0);
        prop_assert!(reopened_open.effects.is_empty());
        prop_assert!(reopened_open.events.is_empty());
        let status = reopened.snapshot().mutation_status("save").expect("status");
        prop_assert_eq!(status.status(), MutationState::Idle);
        prop_assert_eq!(status.data(), &Value::Null);
        prop_assert_eq!(status.error(), None);
    }

    #[test]
    fn streaming_mutation_sources_never_emit_effects_or_events(
        cuts in proptest::collection::vec(0usize..200, 0..8),
    ) {
        let runtime = runtime_with_tools(&["save"]);
        let mut offsets: Vec<usize> = cuts
            .into_iter()
            .map(|cut| cut.min(SOURCE.len()))
            .collect();
        offsets.sort_unstable();
        let (mut session, open) = runtime.streaming();
        prop_assert!(open.effects.is_empty());
        prop_assert!(open.events.is_empty());
        let mut start = 0usize;
        for end in offsets.into_iter().chain(std::iter::once(SOURCE.len())) {
            if end < start {
                continue;
            }
            let outcome = session.push_source(&SOURCE[start..end]);
            prop_assert_eq!(outcome.mode, RuntimeMode::Streaming);
            prop_assert!(outcome.effects.is_empty());
            prop_assert!(outcome.events.is_empty());
            prop_assert!(session.snapshot().mutation_statuses().is_empty());
            start = end;
        }
        let finished = session.finish_source();
        prop_assert_eq!(finished.mode, RuntimeMode::Ready);
        prop_assert!(finished.effects.is_empty());
        prop_assert!(finished.events.is_empty());
        prop_assert_eq!(
            session
                .snapshot()
                .mutation_status("save")
                .expect("status")
                .status(),
            MutationState::Idle
        );
    }
}
