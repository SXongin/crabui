//! Deterministic property tests for public runtime state invariants.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    Command, InstancePath, Object, PersistedMessageState, RequestId, Runtime, RuntimeConfig,
    RuntimeMode, RuntimeOutcome, RuntimeProfile, Session, ToolCatalog, ToolError, ToolOutcome,
    Value,
};
use proptest::prelude::*;

fn reference_runtime() -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    Runtime::new(load_validated_library(), config).expect("valid runtime")
}

fn cross_runtime() -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(["listTickets", "save"]);
    Runtime::new(load_validated_library(), config).expect("valid runtime")
}

const SPLIT_SOURCES: [&str; 3] = [
    "$name = \"Ada\"\n$note = \"\"\nroot = Stack([nameField, send, label])\nnameField = Input(\"name\", \"Name\", $name)\nsend = Button(\"Send\", Action([@Set($note, \"sent\"), @ToAssistant(\"done\")]))\nlabel = Text($name + \":\" + $note)\n",
    "$status = \"open\"\nroot = Stack([statusField, create, Text(tickets.rows[0].title), Text(newTicket.status)])\nstatusField = Input(\"status\", \"Status\", $status)\ncreate = Button(\"Create\", Action([@Run(newTicket), @ToAssistant(\"created\")]))\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\nnewTicket = Mutation(\"save\", {status: $status})\n",
    "$v = 1\n$dropped = [1, 2]\nroot = Stack([Text(\"ok\"), Missing(\"x\")])\n",
];

const SESSION_SOURCE: &str = "root = Stack([field, send, form, status])\nfield = Input(\"note\", \"Note\")\nsend = Button(\"Send\", Action([@Set($note, \"sent\"), @ToAssistant(\"done\")]))\nform = Form(\"contact\", [email, submit])\nemail = Input(\"email\", \"Email\")\nsubmit = Button(\"Submit\", Action([@ToAssistant(\"submit\")]))\nstatus = Text(\"ok\")\n";

#[derive(Debug, Clone)]
enum SessionOperation {
    PushSource(String),
    FinishSource,
    ReplaceSource(String),
    ApplyEdit(String),
    Command(Command),
}

fn apply_operation(session: &mut Session, operation: SessionOperation) -> RuntimeOutcome {
    match operation {
        SessionOperation::PushSource(chunk) => session.push_source(&chunk),
        SessionOperation::FinishSource => session.finish_source(),
        SessionOperation::ReplaceSource(source) => session.replace_source(&source),
        SessionOperation::ApplyEdit(patch) => session.apply_edit(&patch),
        SessionOperation::Command(command) => session.dispatch(command),
    }
}

fn operation(choice: u8, text: &str, payload: &str) -> SessionOperation {
    match choice {
        0 => SessionOperation::PushSource(text.to_owned()),
        1 => SessionOperation::FinishSource,
        2 => SessionOperation::ReplaceSource(text.to_owned()),
        3 => SessionOperation::ApplyEdit(text.to_owned()),
        4 => SessionOperation::Command(Command::FieldChange {
            target: match (choice + 2) % 4 {
                0 => "root.children[0]",
                1 => "root.children[3].children[0]",
                2 => "root",
                _ => "missing.field",
            }
            .parse()
            .expect("path"),
            value: string(payload),
        }),
        5 => SessionOperation::Command(Command::TriggerAction {
            component: match (choice + 1) % 3 {
                0 => "root.children[1]",
                1 => "root.children[3].children[1]",
                _ => "missing.button",
            }
            .parse()
            .expect("path"),
        }),
        6 => {
            let mut patch = Object::new();
            patch.insert("email", string(payload));
            patch.insert("unknown", string(text));
            SessionOperation::Command(Command::SubmitForm {
                form: match (choice + 3) % 3 {
                    0 => "root.children[3]",
                    1 => "root",
                    _ => "missing.form",
                }
                .parse()
                .expect("path"),
                patch,
            })
        }
        7 => SessionOperation::Command(Command::ResolveTool {
            request_id: RequestId::new(u64::from(choice % 6) + 1),
            outcome: if payload.is_empty() {
                ToolOutcome::Error(ToolError::new(text))
            } else {
                ToolOutcome::Success(string(payload))
            },
        }),
        _ => SessionOperation::Command(Command::Refresh {
            query: match payload.len() % 3 {
                0 => "tickets".to_owned(),
                1 => "missing".to_owned(),
                _ => text.to_owned(),
            },
        }),
    }
}

fn field_path(session: &crabui::Session, name: &str) -> InstancePath {
    session
        .snapshot()
        .field_values()
        .iter()
        .find(|field| field.name() == name)
        .map(|field| field.instance_path().clone())
        .expect("field view")
}

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

proptest! {
    #[test]
    fn arbitrary_field_change_commands_are_total_and_deterministic(
        commands in proptest::collection::vec(
            (
                prop_oneof![
                    Just("bound".to_owned()),
                    Just("plain".to_owned()),
                    Just("text".to_owned()),
                    Just("missing".to_owned()),
                    "[a-zA-Z0-9.\\[\\]]{0,16}".prop_map(|raw| format!("path-{raw}")),
                ],
                "[a-zA-Z0-9 ]{0,12}",
            ),
            0..10,
        ),
    ) {
        let source = "$q = \"\"\nroot = Stack([search, note, Text($q)])\nsearch = Input(\"search\", \"S\", $q)\nnote = Input(\"note\", \"N\")\n";
        let runtime = reference_runtime();
        let (mut first, _) = runtime.ready(source, PersistedMessageState::default());
        let (mut second, _) = runtime.ready(source, PersistedMessageState::default());
        let bound = field_path(&first, "search");
        let note = field_path(&first, "note");

        for (kind, value) in commands {
            let target = match kind.as_str() {
                "bound" => bound.clone(),
                "plain" => note.clone(),
                "text" => "root.children[2]".parse().expect("target"),
                "missing" => "missing.field".parse().expect("target"),
                other => other.parse().expect("target"),
            };
            let before = first.snapshot().revision();
            let outcome = first.dispatch(Command::FieldChange {
                target: target.clone(),
                value: string(&value),
            });
            let repeated = second.dispatch(Command::FieldChange {
                target,
                value: string(&value),
            });
            prop_assert_eq!(&outcome, &repeated);
            prop_assert_eq!(outcome.mode, RuntimeMode::Ready);
            prop_assert!(outcome.revision == before || outcome.revision == before + 1);
            prop_assert_eq!(first.snapshot().revision(), outcome.revision);
            prop_assert_eq!(first.snapshot().mode(), outcome.mode);
            prop_assert_eq!(first.snapshot(), second.snapshot());
        }
        prop_assert_eq!(first.snapshot().mode(), RuntimeMode::Ready);
    }

    #[test]
    fn persisted_state_round_trips_state_pristine_and_field_values(
        default_value in "[a-zA-Z0-9 ]{0,10}",
        written_value in "[a-zA-Z0-9 ]{0,10}",
        replacement_default in "[a-zA-Z0-9 ]{0,10}",
    ) {
        let runtime = reference_runtime();
        let source = format!(
            "$q = {default:?}\nroot = Stack([search, Text($q)])\nsearch = Input(\"search\", \"S\", $q)\n",
            default = default_value,
        );
        let (mut session, _) = runtime.ready(&source, PersistedMessageState::default());
        let path = field_path(&session, "search");
        let changed = session.dispatch(Command::FieldChange {
            target: path,
            value: string(&written_value),
        });
        prop_assert_eq!(changed.revision, 1);

        let persisted = session.persisted_state();
        let json = serde_json::to_string(&persisted).expect("serialize persisted state");
        let restored: PersistedMessageState =
            serde_json::from_str(&json).expect("deserialize persisted state");
        prop_assert_eq!(&restored, &persisted);

        let reopened_source = format!(
            "$q = {default:?}\nroot = Stack([search, Text($q)])\nsearch = Input(\"search\", \"S\", $q)\n",
            default = replacement_default,
        );
        let (reopened, _) = runtime.ready(&reopened_source, restored.clone());
        prop_assert_eq!(
            reopened.snapshot().state().get("$q").cloned(),
            Some(string(&written_value))
        );
        let fields = reopened.snapshot().field_values();
        prop_assert_eq!(fields.len(), 1);
        prop_assert_eq!(fields[0].value(), &string(&written_value));
        prop_assert_eq!(reopened.persisted_state(), restored);
    }

    #[test]
    fn source_replacement_and_edit_preserve_user_state_and_field_values(
        initial in "[a-zA-Z0-9 ]{0,10}",
        written in "[a-zA-Z0-9 ]{0,10}",
        next_default in "[a-zA-Z0-9 ]{0,10}",
    ) {
        let runtime = reference_runtime();
        let source = format!(
            "$q = {initial:?}\nroot = Stack([search, Text($q)])\nsearch = Input(\"search\", \"S\", $q)\n",
            initial = initial,
        );
        let (mut session, _) = runtime.ready(&source, PersistedMessageState::default());
        let path = field_path(&session, "search");
        session.dispatch(Command::FieldChange {
            target: path,
            value: string(&written),
        });

        let replaced_source = format!(
            "$q = {next_default:?}\nroot = Stack([search, Text($q)])\nsearch = Input(\"search\", \"S2\", $q)\n",
            next_default = next_default,
        );
        let replaced = session.replace_source(&replaced_source);
        prop_assert_eq!(replaced.mode, RuntimeMode::Ready);
        prop_assert_eq!(
            session.snapshot().state().get("$q").cloned(),
            Some(string(&written))
        );
        prop_assert_eq!(session.snapshot().field_values()[0].value(), &string(&written));

        let edited = session.apply_edit("search = Input(\"search\", \"S3\", $q)\n");
        prop_assert_eq!(edited.mode, RuntimeMode::Ready);
        prop_assert_eq!(
            session.snapshot().state().get("$q").cloned(),
            Some(string(&written))
        );
        prop_assert_eq!(session.snapshot().field_values()[0].value(), &string(&written));
    }
}

proptest! {
    #[test]
    fn arbitrary_chunk_splits_reach_same_final_ready_evaluation(
        cuts in proptest::collection::vec(any::<usize>(), 0..8),
    ) {
        let runtime = cross_runtime();
        for source in SPLIT_SOURCES {
            let (mut streaming, streaming_open) = runtime.streaming();
            prop_assert_eq!(streaming_open.mode, RuntimeMode::Streaming);
            prop_assert!(streaming_open.effects.is_empty());
            prop_assert!(streaming_open.events.is_empty());

            let mut offsets: Vec<usize> = cuts
                .iter()
                .map(|cut| cut % (source.len() + 1))
                .collect();
            offsets.sort_unstable();
            let mut start = 0usize;
            for end in offsets.into_iter().chain(std::iter::once(source.len())) {
                let chunk = &source[start..end];
                let outcome = streaming.push_source(chunk);
                prop_assert_eq!(outcome.mode, RuntimeMode::Streaming);
                prop_assert!(outcome.effects.is_empty());
                prop_assert!(outcome.events.is_empty());
                start = end;
            }

            let finished = streaming.finish_source();
            prop_assert_eq!(finished.mode, RuntimeMode::Ready);
            let (ready, ready_open) = runtime.ready(source, PersistedMessageState::default());
            prop_assert_eq!(ready_open.mode, RuntimeMode::Ready);
            prop_assert_eq!(&finished.effects, &ready_open.effects);
            prop_assert_eq!(&finished.events, &ready_open.events);
            prop_assert_eq!(
                streaming.snapshot().evaluated_tree(),
                ready.snapshot().evaluated_tree()
            );
            prop_assert_eq!(streaming.snapshot().state(), ready.snapshot().state());
            prop_assert_eq!(
                streaming.snapshot().state_defaults(),
                ready.snapshot().state_defaults()
            );
            prop_assert_eq!(
                streaming.snapshot().field_values(),
                ready.snapshot().field_values()
            );
            prop_assert_eq!(streaming.snapshot().forms(), ready.snapshot().forms());
            prop_assert_eq!(
                streaming.snapshot().field_issues(),
                ready.snapshot().field_issues()
            );
            prop_assert_eq!(
                streaming.snapshot().query_statuses(),
                ready.snapshot().query_statuses()
            );
            prop_assert_eq!(
                streaming.snapshot().mutation_statuses(),
                ready.snapshot().mutation_statuses()
            );
            prop_assert_eq!(
                streaming.snapshot().diagnostics(),
                ready.snapshot().diagnostics()
            );
        }
    }

    #[test]
    fn arbitrary_session_operation_sequences_are_deterministic_and_keep_mode_revision_consistent(
        start_ready in any::<bool>(),
        ops in proptest::collection::vec(
            (
                0u8..9,
                "[a-zA-Z0-9 =\"().\\[\\]]{0,24}",
                "[a-zA-Z0-9 _-]{0,8}",
            ),
            0..12,
        ),
    ) {
        let runtime = cross_runtime();
        let (mut first, first_open) = if start_ready {
            runtime.ready(SESSION_SOURCE, PersistedMessageState::default())
        } else {
            runtime.streaming()
        };
        let (mut second, second_open) = if start_ready {
            runtime.ready(SESSION_SOURCE, PersistedMessageState::default())
        } else {
            runtime.streaming()
        };
        prop_assert_eq!(&first_open, &second_open);
        let mut ready_seen = start_ready;

        for (choice, text, payload) in ops {
            let op = operation(choice, &text, &payload);
            let before_revision = first.snapshot().revision();
            let before_mode = first.snapshot().mode();
            let first_outcome = apply_operation(&mut first, op.clone());
            let second_outcome = apply_operation(&mut second, op);
            prop_assert_eq!(&first_outcome, &second_outcome);
            prop_assert_eq!(first.snapshot(), second.snapshot());
            prop_assert_eq!(first_outcome.mode, first.snapshot().mode());
            prop_assert_eq!(first_outcome.revision, first.snapshot().revision());
            prop_assert!(
                first_outcome.revision == before_revision
                    || first_outcome.revision == before_revision.saturating_add(1)
            );
            if first_outcome.mode == RuntimeMode::Streaming {
                prop_assert!(first_outcome.effects.is_empty());
                prop_assert!(first_outcome.events.is_empty());
            }
            if before_mode == RuntimeMode::Ready || ready_seen {
                prop_assert_eq!(first_outcome.mode, RuntimeMode::Ready);
            }
            if first_outcome.mode == RuntimeMode::Ready {
                ready_seen = true;
            }
        }
        prop_assert_eq!(first.snapshot(), second.snapshot());
    }
}
