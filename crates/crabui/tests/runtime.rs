//! Public-API tests for the Spec 3 runtime session and rendering core.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    Runtime, RuntimeConfig, RuntimeProfile, ToolCatalog, ToolKind, ToolOutcome, ToolRequest,
};

fn assert_send_sync<T: Send + Sync>() {}
fn assert_send<T: Send>() {}

#[test]
fn runtime_default_config_is_neutral_and_runtime_is_send_sync() {
    assert_send_sync::<Runtime>();
    assert_send::<crabui::Session>();

    let library = load_validated_library();
    let config = RuntimeConfig::default();
    assert!(config.profile.forms().is_empty());
    assert!(config.profile.fields().is_empty());
    assert!(config.profile.triggers().is_empty());
    assert!(config.tools.is_empty());
    assert!(config.custom_functions.is_empty());
    assert_eq!(config.limits, crabui::Limits::default());

    let runtime = Runtime::new(library, config).expect("default config is valid");
    assert_send_sync::<Runtime>();
    assert!(format!("{runtime:?}").contains("Runtime"));
}

#[test]
fn reference_profile_maps_fixture_form_input_and_button_trigger() {
    let profile = RuntimeProfile::reference();

    let form = profile
        .form_component("Form")
        .expect("reference profile maps Form");
    assert_eq!(form.component(), "Form");
    assert_eq!(form.name_prop(), "name");
    assert_eq!(form.action_prop(), None);

    let field = profile
        .field_component("Input")
        .expect("reference profile maps Input");
    assert_eq!(field.component(), "Input");
    assert_eq!(field.name_prop(), "name");
    assert_eq!(field.value_prop(), "value");
    assert_eq!(field.component_type(), "input");
    assert!(field.bindable());
    assert_eq!(field.rules_prop(), Some("rules"));
    assert_eq!(field.options_prop(), None);
    assert_eq!(field.label_prop(), None);

    assert_eq!(profile.trigger_action("Button"), Some("action"));
    assert_eq!(profile.trigger_action("Text"), None);

    let mut config = RuntimeConfig::default();
    config.profile = profile;
    Runtime::new(load_validated_library(), config).expect("reference profile is valid");
}

#[test]
fn runtime_construction_is_validated_against_the_library_profile() {
    let library = load_validated_library();

    let mut unknown_component = RuntimeConfig::default();
    unknown_component.profile = RuntimeProfile::new().with_form_component("Missing", "name");
    let error = Runtime::new(library.clone(), unknown_component).expect_err("unknown component");
    assert_eq!(error.code(), "unknown-component");
    assert!(error.to_string().contains("Missing"));
    let _: &dyn std::error::Error = &error;
    assert!(format!("{error:?}").contains("ConfigError"));

    let mut unknown_prop = RuntimeConfig::default();
    unknown_prop.profile =
        RuntimeProfile::new().with_field_component("Input", "name", "missing", "input");
    let error = Runtime::new(library.clone(), unknown_prop).expect_err("unknown prop");
    assert_eq!(error.code(), "unknown-prop");
    assert!(error.to_string().contains("missing"));

    let conflict_form = RuntimeProfile::new()
        .with_form_component("Input", "name")
        .with_field_component("Input", "name", "value", "input");
    let mut conflict = RuntimeConfig::default();
    conflict.profile = conflict_form.clone();
    let error = Runtime::new(library.clone(), conflict).expect_err("conflicting roles");
    assert_eq!(error.code(), "conflicting-mapping");

    let mut trigger_unknown = RuntimeConfig::default();
    trigger_unknown.profile = RuntimeProfile::new().with_trigger_action("Button", "missing");
    let error = Runtime::new(library.clone(), trigger_unknown).expect_err("unknown trigger prop");
    assert_eq!(error.code(), "unknown-prop");

    let duplicate_profile = RuntimeProfile::new()
        .with_field_component("Input", "name", "value", "input")
        .with_field_component("Input", "name", "value", "input");
    let mut duplicate = RuntimeConfig::default();
    duplicate.profile = duplicate_profile;
    let error = Runtime::new(library, duplicate).expect_err("duplicate field mapping");
    assert_eq!(error.code(), "conflicting-mapping");
}

#[test]
fn effects_vocabulary_exposes_ordered_case_sensitive_tool_catalog_and_outcomes() {
    let catalog = ToolCatalog::from_iter(["Search", "search", "summarize"]);
    assert_eq!(
        catalog.iter().collect::<Vec<_>>(),
        ["Search", "search", "summarize"]
    );
    assert!(catalog.contains("Search"));
    assert!(!catalog.contains("SEARCH"));
    let mut catalog = ToolCatalog::new();
    assert!(catalog.is_empty());
    assert!(catalog.insert("first"));
    assert!(!catalog.insert("first"));
    catalog.push("Second");
    assert_eq!(catalog.len(), 2);
    assert_eq!(catalog.iter().collect::<Vec<_>>(), ["first", "Second"]);

    let request = ToolRequest {
        request_id: crabui::effects::RequestId::new(7),
        tool: "search".to_owned(),
        arguments: crabui::Object::new(),
        kind: ToolKind::Query,
    };
    assert_eq!(request.request_id().as_u64(), 7);
    assert_eq!(request.tool(), "search");
    assert_eq!(request.kind(), ToolKind::Query);
    let outcome = ToolOutcome::Success(crabui::Value::Null);
    let _ = ToolOutcome::Error(crabui::effects::ToolError {
        code: None,
        message: "boom".to_owned(),
    });
    assert!(matches!(outcome, ToolOutcome::Success(_)));
}

#[test]
fn streaming_session_pushes_chunks_and_finishes_at_ready_with_batch_parity() {
    let library = load_validated_library();
    let runtime = Runtime::new(library.clone(), RuntimeConfig::default()).expect("valid runtime");

    let (mut session, open) = runtime.streaming();
    assert_eq!(open.mode, crabui::RuntimeMode::Streaming);
    assert_eq!(open.revision, 0);
    assert!(open.effects.is_empty());
    assert!(open.events.is_empty());
    assert!(open.diagnostics.is_empty());
    assert_eq!(session.snapshot().mode(), crabui::RuntimeMode::Streaming);
    assert_eq!(session.snapshot().revision(), 0);
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert!(session.snapshot().state().is_empty());
    assert!(session.snapshot().diagnostics().is_empty());

    let first = session.push_source("root = Stack([Text(\"Hel");
    assert_eq!(first.mode, crabui::RuntimeMode::Streaming);
    assert_eq!(first.revision, 1);
    assert!(first.effects.is_empty());
    assert!(first.events.is_empty());
    assert!(first.diagnostics.is_empty());
    // Streaming previews use implicit closing for the pending tail.
    let preview = session
        .snapshot()
        .evaluated_tree()
        .root()
        .expect("preview root");
    assert!(
        matches!(preview, crabui::Node::Component(component) if component.component() == "Stack")
    );

    let second = session.push_source("lo\")])\n");
    assert_eq!(second.revision, 2);
    assert_eq!(second.mode, crabui::RuntimeMode::Streaming);
    assert!(second.diagnostics.is_empty());

    let finished = session.finish_source();
    assert_eq!(finished.mode, crabui::RuntimeMode::Ready);
    assert_eq!(finished.revision, 3);
    assert!(finished.effects.is_empty());
    assert!(finished.events.is_empty());
    assert!(finished.diagnostics.is_empty());
    assert_eq!(session.snapshot().mode(), crabui::RuntimeMode::Ready);
    assert_eq!(session.snapshot().revision(), 3);

    let source = "root = Stack([Text(\"Hello\")])\n";
    let batch = crabui::parse_with_functions_and_limits(
        source,
        &library,
        &crabui::CustomFunctions::new(),
        &crabui::Limits::default(),
    );
    assert_eq!(session.snapshot().evaluated_tree(), batch.evaluated_tree());
    assert_eq!(session.snapshot().state(), batch.state_defaults());
}

#[test]
fn ready_session_exposes_tree_state_defaults_mode_revision_and_diagnostics() {
    let library = load_validated_library();
    let runtime = Runtime::new(library.clone(), RuntimeConfig::default()).expect("valid runtime");
    let source = "$v = \"x\"\nroot = Stack([Text($v), Input(\"q\", null, $v)])\n";

    let (first, outcome) = runtime.ready(source, crabui::PersistedMessageState::default());
    assert_eq!(outcome.mode, crabui::RuntimeMode::Ready);
    assert_eq!(outcome.revision, 0);
    assert!(outcome.effects.is_empty());
    assert!(outcome.events.is_empty());
    assert_eq!(outcome.diagnostics, first.snapshot().diagnostics());
    assert_eq!(first.snapshot().mode(), crabui::RuntimeMode::Ready);
    assert_eq!(first.snapshot().revision(), 0);
    assert_eq!(
        first.snapshot().state_defaults().get("$v"),
        Some(&crabui::Value::String("x".to_owned()))
    );
    assert_eq!(first.snapshot().state(), first.snapshot().state_defaults());
    assert!(first.snapshot().evaluated_tree().root().is_some());
    assert!(first.snapshot().diagnostics().is_empty());

    let (second, second_outcome) = runtime.ready(source, crabui::PersistedMessageState::default());
    assert_eq!(second.snapshot(), first.snapshot());
    assert_eq!(second_outcome, outcome);
    assert_eq!(
        second.snapshot().evaluated_tree(),
        first.snapshot().evaluated_tree()
    );

    let broken = "root = Missing([Text(\"x\")])\n";
    let (session, diagnostic_outcome) =
        runtime.ready(broken, crabui::PersistedMessageState::default());
    assert_eq!(
        diagnostic_outcome.diagnostics,
        session.snapshot().diagnostics()
    );
    assert!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == "unknown-component")
    );
}

#[test]
fn session_exposes_canonical_serialization_for_runtime_snapshots() {
    let library = load_validated_library();
    let runtime = Runtime::new(library.clone(), RuntimeConfig::default()).expect("valid runtime");
    let source = "$v = \"x\"\nroot = Stack([Text($v)])\n";
    let (session, _) = runtime.ready(source, crabui::PersistedMessageState::default());

    let serialized = crabui::serialize(session.snapshot(), &library);
    let reparsed = crabui::parse(&serialized, &library);
    assert_eq!(
        reparsed.evaluated_tree(),
        session.snapshot().evaluated_tree(),
        "serialized: {serialized}"
    );
    assert_eq!(
        crabui::serialize::serialize(session.snapshot(), &library),
        serialized
    );
    assert_eq!(session.snapshot().serialize(&library), serialized);
}

fn target(path: &str) -> crabui::InstancePath {
    path.parse().expect("valid instance path")
}

#[test]
fn invalid_mode_transitions_are_diagnostic_noops_without_revision_changes() {
    let library = load_validated_library();
    let runtime = Runtime::new(library, RuntimeConfig::default()).expect("valid runtime");

    let (mut ready, _) = runtime.ready(
        "root = Stack([Text(\"ok\")])\n",
        crabui::PersistedMessageState::default(),
    );
    let ready_before = ready.snapshot().clone();

    let outcome = ready.push_source("ignored");
    assert_eq!(outcome.mode, crabui::RuntimeMode::Ready);
    assert_eq!(outcome.revision, 0);
    assert!(outcome.effects.is_empty());
    assert!(outcome.events.is_empty());
    assert_eq!(outcome.diagnostics.len(), 1);
    assert_eq!(
        outcome.diagnostics[0].source(),
        crabui::DiagnosticSource::Runtime
    );
    assert_eq!(outcome.diagnostics[0].code(), "runtime-error");
    assert_eq!(ready.snapshot(), &ready_before);

    let outcome = ready.finish_source();
    assert_eq!(outcome.revision, 0);
    assert_eq!(outcome.diagnostics[0].code(), "runtime-error");
    assert_eq!(ready.snapshot(), &ready_before);

    let (mut streaming, _) = runtime.streaming();
    let streaming_before = streaming.snapshot().clone();

    let outcome = streaming.replace_source("root = Text(\"x\")");
    assert_eq!(outcome.mode, crabui::RuntimeMode::Streaming);
    assert_eq!(outcome.revision, 0);
    assert_eq!(outcome.diagnostics[0].code(), "runtime-error");
    assert_eq!(streaming.snapshot(), &streaming_before);

    let outcome = streaming.apply_edit("root = Text(\"x\")");
    assert_eq!(outcome.revision, 0);
    assert_eq!(outcome.diagnostics[0].code(), "runtime-error");
    assert_eq!(streaming.snapshot(), &streaming_before);

    let outcome = streaming.dispatch(crabui::Command::TriggerAction {
        component: target("root"),
    });
    assert_eq!(outcome.revision, 0);
    assert_eq!(outcome.diagnostics[0].code(), "runtime-error");
    assert_eq!(streaming.snapshot(), &streaming_before);

    let pushed = streaming.push_source("root = Text(\"a\")\n");
    assert_eq!(pushed.revision, 1);
    let finished = streaming.finish_source();
    assert_eq!(finished.mode, crabui::RuntimeMode::Ready);
    assert_eq!(finished.revision, 2);
    let after_finish = streaming.snapshot().clone();
    let second_finish = streaming.finish_source();
    assert_eq!(second_finish.mode, crabui::RuntimeMode::Ready);
    assert_eq!(second_finish.revision, 2);
    assert_eq!(second_finish.diagnostics[0].code(), "runtime-error");
    assert_eq!(streaming.snapshot(), &after_finish);
}

#[test]
fn unknown_command_targets_are_diagnostic_noops_without_panics() {
    let library = load_validated_library();
    let runtime = Runtime::new(library, RuntimeConfig::default()).expect("valid runtime");
    let (mut session, _) = runtime.ready(
        "root = Stack([Text(\"ok\")])\n",
        crabui::PersistedMessageState::default(),
    );
    let before = session.snapshot().clone();

    let commands = [
        crabui::Command::FieldChange {
            target: target("missing.field"),
            value: crabui::Value::String("x".to_owned()),
        },
        crabui::Command::TriggerAction {
            component: target("missing.button"),
        },
        crabui::Command::SubmitForm {
            form: target("missing.form"),
            patch: crabui::Object::new(),
        },
        crabui::Command::ResolveTool {
            request_id: crabui::RequestId::new(42),
            outcome: ToolOutcome::Error(crabui::ToolError::new("unknown request")),
        },
    ];
    for command in commands {
        let outcome = session.dispatch(command);
        assert_eq!(outcome.mode, crabui::RuntimeMode::Ready);
        assert_eq!(outcome.revision, 0);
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
}

#[test]
fn revisions_increment_by_one_and_outcome_diagnostics_are_newly_added_deltas() {
    let library = load_validated_library();
    let runtime = Runtime::new(library, RuntimeConfig::default()).expect("valid runtime");
    let valid = "$v = 1\nroot = Stack([Text(\"a\")])\n";
    let broken = "root = Missing()\n";
    let (mut session, _) = runtime.ready(valid, crabui::PersistedMessageState::default());
    assert_eq!(session.snapshot().revision(), 0);

    let outcome = session.replace_source(broken);
    assert_eq!(outcome.mode, crabui::RuntimeMode::Ready);
    assert_eq!(outcome.revision, 1);
    assert!(outcome.effects.is_empty());
    assert!(outcome.events.is_empty());
    assert!(!outcome.diagnostics.is_empty());
    assert!(
        outcome
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "unknown-component")
    );
    assert_eq!(session.snapshot().diagnostics(), &outcome.diagnostics);

    let repeated = session.replace_source(broken);
    assert_eq!(repeated.revision, 2);
    assert!(repeated.diagnostics.is_empty());
    assert_eq!(
        session.snapshot().diagnostics().len(),
        outcome.diagnostics.len()
    );

    let recovered = session.replace_source("root = Stack([Text(\"ok\")])\n");
    assert_eq!(recovered.revision, 3);
    assert!(
        recovered.diagnostics.is_empty(),
        "diagnostic removals must not appear in outcome deltas"
    );
    assert!(session.snapshot().diagnostics().is_empty());

    let added_again = session.replace_source(broken);
    assert_eq!(added_again.revision, 4);
    assert_eq!(added_again.diagnostics, outcome.diagnostics);

    let edited = session.apply_edit("root = Stack([Text(\"edited\")])\n");
    assert_eq!(edited.revision, 5);
    assert!(edited.diagnostics.is_empty());
    let root = session
        .snapshot()
        .evaluated_tree()
        .root()
        .expect("edited tree");
    let text = match root {
        crabui::Node::Component(stack) => stack.children()[0].clone(),
        other => panic!("expected Stack root, got {other:?}"),
    };
    let child = match text {
        crabui::Node::Component(text) => text,
        other => panic!("expected Text child, got {other:?}"),
    };
    assert_eq!(
        child.props()[0].value(),
        &crabui::Node::Value(crabui::Value::String("edited".to_owned()))
    );
}

#[test]
fn evaluation_step_limit_overflow_aborts_atomically_preserves_state_and_recovers() {
    let library = load_validated_library();
    let mut config = RuntimeConfig::default();
    config.limits = crabui::Limits::default().with_max_eval_steps(8);
    let runtime = Runtime::new(library, config).expect("valid runtime");

    let good = "$v = 1\nroot = Stack([Text(\"ok\")])\n";
    let expensive =
        "$s = @Count(@Filter([1, 2, 3, 4, 5], \"\", \">\", 0))\nroot = Stack([Text(\"ok\")])\n";
    let (mut session, open) = runtime.ready(good, crabui::PersistedMessageState::default());
    assert!(
        session.snapshot().evaluated_tree().root().is_some(),
        "simple source must evaluate within the step limit: {:?}",
        session.snapshot().diagnostics()
    );
    assert_eq!(session.snapshot().diagnostics(), &open.diagnostics);
    let persisted_before = session.persisted_state();
    assert!(persisted_before != crabui::PersistedMessageState::default());

    let failed = session.replace_source(expensive);
    assert_eq!(failed.mode, crabui::RuntimeMode::Ready);
    assert_eq!(failed.revision, 1);
    assert!(failed.effects.is_empty());
    assert!(failed.events.is_empty());
    assert_eq!(failed.diagnostics.len(), 1);
    assert_eq!(failed.diagnostics[0].code(), "limit-exceeded");
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert_eq!(session.persisted_state(), persisted_before);

    let recovered = session.replace_source("root = Stack([Text(\"recovered\")])\n");
    assert_eq!(recovered.revision, 2);
    assert!(
        recovered.diagnostics.is_empty(),
        "recovery diagnostics must report removal as an empty delta: {:?}",
        recovered.diagnostics
    );
    assert!(recovered.effects.is_empty());
    assert!(recovered.events.is_empty());
    assert!(session.snapshot().evaluated_tree().root().is_some());
    assert!(session.snapshot().diagnostics().is_empty());
    assert_eq!(session.persisted_state(), persisted_before);
}

#[test]
fn snapshot_diagnostics_order_parser_before_runtime_and_are_deterministic() {
    let library = load_validated_library();
    let runtime = Runtime::new(library, RuntimeConfig::default()).expect("valid runtime");
    // Both diagnostics belong to `root`; snapshot order must still place the
    // parser unknown-function diagnostic before the runtime no-root diagnostic
    // regardless of code/path tie-breaks.
    let source = "root = @NoSuch()\n";
    let (first, first_outcome) = runtime.ready(source, crabui::PersistedMessageState::default());
    let diagnostics = first.snapshot().diagnostics();
    assert!(
        diagnostics.len() >= 2,
        "source should produce both parser and runtime diagnostics: {diagnostics:?}"
    );
    let first_runtime = diagnostics
        .iter()
        .position(|diagnostic| diagnostic.source() == crabui::DiagnosticSource::Runtime)
        .expect("runtime no-root diagnostic");
    let last_parser = diagnostics
        .iter()
        .rposition(|diagnostic| diagnostic.source() == crabui::DiagnosticSource::Parser)
        .expect("parser unknown-function diagnostic");
    assert!(
        last_parser < first_runtime,
        "parser diagnostics must precede runtime diagnostics: {diagnostics:?}"
    );
    assert_eq!(first_outcome.diagnostics, diagnostics);

    let (second, _) = runtime.ready(source, crabui::PersistedMessageState::default());
    assert_eq!(second.snapshot().diagnostics(), diagnostics);
}

fn nested_state_source(default_value: &str) -> String {
    let mut source = format!("$v = \"{default_value}\"\nroot = ");
    for _ in 0..70 {
        source.push('[');
    }
    source.push('1');
    for _ in 0..70 {
        source.push(']');
    }
    source.push('\n');
    source
}

#[test]
fn non_fatal_nesting_limit_still_applies_surviving_state_defaults() {
    let library = load_validated_library();
    let runtime = Runtime::new(library, RuntimeConfig::default()).expect("valid runtime");
    let nested = nested_state_source("default");

    let (mut session, open) = runtime.ready(&nested, crabui::PersistedMessageState::default());
    assert_eq!(open.diagnostics, session.snapshot().diagnostics());
    assert!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded"),
        "expected non-fatal nesting limit diagnostic: {:?}",
        session.snapshot().diagnostics()
    );
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert_eq!(
        session.snapshot().state().get("$v"),
        Some(&crabui::Value::String("default".to_owned()))
    );

    let replaced = session.replace_source(&nested);
    assert_eq!(replaced.revision, 1);
    assert_eq!(
        session.snapshot().state().get("$v"),
        Some(&crabui::Value::String("default".to_owned()))
    );

    let edited = session.apply_edit("$w = \"added\"\n");
    assert_eq!(edited.revision, 2);
    assert_eq!(
        session.snapshot().state().get("$v"),
        Some(&crabui::Value::String("default".to_owned()))
    );
    assert_eq!(
        session.snapshot().state().get("$w"),
        Some(&crabui::Value::String("added".to_owned()))
    );

    let (mut streaming, _) = runtime.streaming();
    let pushed = streaming.push_source(&nested);
    assert_eq!(pushed.mode, crabui::RuntimeMode::Streaming);
    assert_eq!(
        streaming.snapshot().state().get("$v"),
        Some(&crabui::Value::String("default".to_owned()))
    );
    let finished = streaming.finish_source();
    assert_eq!(finished.mode, crabui::RuntimeMode::Ready);
    assert_eq!(
        streaming.snapshot().state().get("$v"),
        Some(&crabui::Value::String("default".to_owned()))
    );
}

#[test]
fn fatal_merge_after_oversized_replace_keeps_stored_source() {
    let library = load_validated_library();
    let runtime = Runtime::new(library, RuntimeConfig::default()).expect("valid runtime");
    let max = crabui::Limits::default().max_source_bytes();
    let oversized = "x".repeat(max + 1);
    let (mut session, _) = runtime.ready(
        "root = Text(\"ok\")\n",
        crabui::PersistedMessageState::default(),
    );

    let replaced = session.replace_source(&oversized);
    assert_eq!(replaced.revision, 1);
    assert!(
        replaced
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded")
    );
    assert!(session.source() == oversized);

    let failed = session.apply_edit("root = Text(\"x\")\n");
    assert_eq!(failed.revision, 2);
    assert!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded")
    );
    assert!(session.snapshot().evaluated_tree().is_empty());
    assert!(
        session.source() == oversized,
        "fatal merge must retain the stored source"
    );

    let still_fatal = session.apply_edit("root = Text(\"y\")\n");
    assert_eq!(still_fatal.revision, 3);
    assert!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded")
    );
    assert!(session.source() == oversized);
}

#[test]
fn fatal_merge_preserves_stored_source_for_subsequent_edits() {
    let library = load_validated_library();
    let runtime = Runtime::new(library, RuntimeConfig::default()).expect("valid runtime");
    let source = "$v = \"kept\"\nroot = Stack([Text(\"a\")])\n";
    let (mut session, _) = runtime.ready(source, crabui::PersistedMessageState::default());

    let oversized_patch = "x = 1\n".repeat(45_000);
    assert!(oversized_patch.len() > crabui::Limits::default().max_source_bytes());
    let failed = session.apply_edit(&oversized_patch);
    assert_eq!(failed.revision, 1);
    assert!(
        failed
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded")
    );
    assert_eq!(session.source(), source);
    assert!(session.snapshot().evaluated_tree().is_empty());

    let edited = session.apply_edit("root = Stack([Text(\"b\")])\n");
    assert_eq!(edited.revision, 2);
    assert!(edited.diagnostics.is_empty());
    assert_eq!(
        session.source(),
        "$v = \"kept\"\nroot = Stack([Text(\"b\")])\n"
    );
    assert_eq!(
        session.snapshot().state().get("$v"),
        Some(&crabui::Value::String("kept".to_owned()))
    );
    let root = session
        .snapshot()
        .evaluated_tree()
        .root()
        .expect("edited root");
    assert!(matches!(root, crabui::Node::Component(component) if component.component() == "Stack"));
}

#[test]
fn non_fatal_delete_all_edit_commits_empty_source() {
    let library = load_validated_library();
    let runtime = Runtime::new(library, RuntimeConfig::default()).expect("valid runtime");
    let source = "$v = \"kept\"\nroot = Stack([Text(\"a\")])\n";
    let (mut session, _) = runtime.ready(source, crabui::PersistedMessageState::default());

    let deleted = session.apply_edit("$v = null\nroot = null\n");
    assert_eq!(deleted.revision, 1);
    assert!(
        deleted
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "limit-exceeded"
                && diagnostic.code() != "parse-exception"),
        "delete-all merge must not be fatal: {:?}",
        deleted.diagnostics
    );
    assert_eq!(
        session.source(),
        "",
        "non-fatal empty merge must replace the stored source"
    );
    assert!(session.snapshot().evaluated_tree().is_empty());

    let edited = session.apply_edit("root = Stack([Text(\"b\")])\n");
    assert_eq!(edited.revision, 2);
    assert_eq!(session.source(), "root = Stack([Text(\"b\")])");
    assert!(
        !session.source().contains("$v"),
        "deleted statement must not be resurrected from a stale stored source"
    );
    let root = session
        .snapshot()
        .evaluated_tree()
        .root()
        .expect("edited root");
    assert!(matches!(root, crabui::Node::Component(component) if component.component() == "Stack"));
}

#[test]
fn streaming_source_stops_growing_when_parser_latches_on_source_limit() {
    let library = load_validated_library();
    let mut config = RuntimeConfig::default();
    config.limits = crabui::Limits::default().with_max_source_bytes(32);
    let runtime = Runtime::new(library, config).expect("valid runtime");

    let (mut session, _) = runtime.streaming();
    let first = "$v = 1\n";
    let initial = session.push_source(first);
    assert_eq!(initial.revision, 1);
    assert_eq!(session.source(), first);

    let crossed = "root = Stack([Text(\"this chunk crosses the byte limit\")])\n";
    assert!(first.len() + crossed.len() > 32);
    let latched = session.push_source(crossed);
    assert_eq!(latched.revision, 2);
    assert!(
        latched
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "limit-exceeded")
    );
    assert!(
        session.source() == first,
        "source must mirror the parser and ignore the latched chunk"
    );
    assert!(session.source().len() <= 32);

    let huge = "x".repeat(1_048_576);
    let ignored = session.push_source(&huge);
    assert_eq!(ignored.revision, 3);
    assert!(
        session.source() == first,
        "source must not grow after the parser latched"
    );
    assert!(session.source().len() <= 32);
}

#[test]
fn persisted_state_is_opaque_cloneable_default_serializable_and_debuggable() {
    fn assert_traits<T>()
    where
        T: Clone
            + std::fmt::Debug
            + Default
            + serde::Serialize
            + for<'de> serde::Deserialize<'de>
            + Send
            + Sync,
    {
    }
    assert_traits::<crabui::PersistedMessageState>();

    let state = crabui::PersistedMessageState::default();
    let cloned = state.clone();
    assert_eq!(cloned, state);
    assert!(format!("{state:?}").contains("PersistedMessageState"));
    let json = serde_json::to_string(&state).expect("serialize persisted state");
    let restored: crabui::PersistedMessageState =
        serde_json::from_str(&json).expect("deserialize persisted state");
    assert_eq!(restored, state);

    let _: fn(&crabui::RuntimeSnapshot, &crabui::ValidatedLibrary) -> String = crabui::serialize;
}
