//! Public-API tests for additive profile and form-descriptor metadata.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::{
    FieldComponentProfile, PersistedMessageState, Runtime, RuntimeConfig, RuntimeProfile,
};

#[test]
fn binding_derived_field_profile_uses_variable_name_without_dollar() {
    let library = load_validated_library();
    let profile = RuntimeProfile::new()
        .with_form_component("Form", "name")
        .with_field(FieldComponentProfile::from_binding(
            "Input", "value", "text",
        ))
        .with_trigger_action("Button", "action");
    let mut config = RuntimeConfig::default();
    config.profile = profile;
    let runtime = Runtime::new(library, config).expect("binding-derived profile is valid");

    let source =
        "$email = \"\"\nroot = Form(\"signup\", [Input(\"ignored\", \"Email\", $email)])\n";
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let forms = session.snapshot().forms();
    assert_eq!(forms.len(), 1, "{forms:?}");
    let field = &forms[0].fields()[0];
    assert_eq!(field.name(), "email");
    assert_eq!(field.target_variable(), Some("$email"));
    assert!(field.binding());
    assert_eq!(field.component_type(), "text");
}

#[test]
fn binding_derived_field_profile_validates_only_referenced_props() {
    let library = load_validated_library();
    let runtime_with = |field: FieldComponentProfile| {
        let mut config = RuntimeConfig::default();
        config.profile = RuntimeProfile::new().with_field(field);
        Runtime::new(library.clone(), config)
    };

    runtime_with(FieldComponentProfile::from_binding(
        "Input", "value", "text",
    ))
    .expect("derived profile ignores the empty name prop");
    runtime_with(
        FieldComponentProfile::new("Input", "missing-name", "value", "text")
            .with_name_from_binding(true),
    )
    .expect("derived profile ignores a configured name prop");

    let error = runtime_with(FieldComponentProfile::from_binding(
        "Input", "missing", "text",
    ))
    .expect_err("missing value prop");
    assert_eq!(error.code(), "unknown-prop");
    assert_eq!(error.prop(), Some("missing"));

    let error = runtime_with(FieldComponentProfile::from_binding(
        "Missing", "value", "text",
    ))
    .expect_err("missing component");
    assert_eq!(error.code(), "unknown-component");
    assert_eq!(error.component(), Some("Missing"));
}

fn string(value: &str) -> crabui::Value {
    crabui::Value::String(value.to_owned())
}

#[test]
fn field_descriptors_expose_profile_declared_label_and_options_metadata() {
    let library = load_validated_library();
    let profile = RuntimeProfile::new()
        .with_form_component("Form", "name")
        .with_field(
            FieldComponentProfile::from_binding("Input", "value", "text")
                .with_label_prop("placeholder"),
        )
        .with_field(
            FieldComponentProfile::from_binding("Select", "value", "select")
                .with_label_prop("name")
                .with_options_prop("items"),
        );
    let mut config = RuntimeConfig::default();
    config.profile = profile;
    let runtime = Runtime::new(library, config).expect("profile with metadata props is valid");

    let source = r#"$email = ""
$team = ""
root = Form("signup", [emailField, teamField])
emailField = Input("ignored", "Email address", $email)
teamField = Select("Team", [SelectItem("core", "Core"), SelectItem("ops", "Ops")], $team)
"#;
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let forms = session.snapshot().forms();
    assert_eq!(forms.len(), 1, "{forms:?}");
    let fields = forms[0].fields();
    assert_eq!(fields.len(), 2, "{fields:?}");
    assert_eq!(fields[0].name(), "email");
    assert_eq!(fields[0].label(), Some("Email address"));
    assert_eq!(fields[0].options(), None);
    assert_eq!(fields[1].name(), "team");
    assert_eq!(fields[1].label(), Some("Team"));

    let options = fields[1].options().expect("select options metadata");
    let crabui::Value::Array(options) = options else {
        panic!("expected option array, got {options:?}");
    };
    assert_eq!(options.len(), 2, "{options:?}");
    let first = match &options[0] {
        crabui::Value::Object(entry) => entry,
        other => panic!("expected option object, got {other:?}"),
    };
    assert_eq!(first.get("value"), Some(&string("core")));
    assert_eq!(first.get("label"), Some(&string("Core")));
    let second = match &options[1] {
        crabui::Value::Object(entry) => entry,
        other => panic!("expected option object, got {other:?}"),
    };
    assert_eq!(second.get("value"), Some(&string("ops")));
    assert_eq!(second.get("label"), Some(&string("Ops")));
}
