//! Deterministic property tests for public runtime state invariants.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    Command, InstancePath, PersistedMessageState, Runtime, RuntimeConfig, RuntimeMode,
    RuntimeProfile, Value,
};
use proptest::prelude::*;

fn reference_runtime() -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    Runtime::new(load_validated_library(), config).expect("valid runtime")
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
        prop_assert_eq!(reopened.snapshot().state().get("$q"), Some(&string(&written_value)));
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
        prop_assert_eq!(session.snapshot().state().get("$q"), Some(&string(&written)));
        prop_assert_eq!(session.snapshot().field_values()[0].value(), &string(&written));

        let edited = session.apply_edit("search = Input(\"search\", \"S3\", $q)\n");
        prop_assert_eq!(edited.mode, RuntimeMode::Ready);
        prop_assert_eq!(session.snapshot().state().get("$q"), Some(&string(&written)));
        prop_assert_eq!(session.snapshot().field_values()[0].value(), &string(&written));
    }
}
