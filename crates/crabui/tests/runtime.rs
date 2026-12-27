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
