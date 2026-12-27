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
