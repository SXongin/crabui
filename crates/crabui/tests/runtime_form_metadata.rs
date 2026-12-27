//! Public-API tests for additive profile and form-descriptor metadata.

#[allow(dead_code)]
mod common;

use common::{load_library_text, load_validated_library};
use crabui::{
    FieldComponentProfile, FormComponentProfile, LibrarySpec, PersistedMessageState, Runtime,
    RuntimeConfig, RuntimeProfile, ValidatedLibrary,
};
use serde_json::json;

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
fn binding_derived_field_profile_accepts_field_changes_by_component_path() {
    let library = load_validated_library();
    let profile = RuntimeProfile::new()
        .with_form_component("Form", "name")
        .with_field(FieldComponentProfile::from_binding(
            "Input", "value", "text",
        ));
    let mut config = RuntimeConfig::default();
    config.profile = profile;
    let runtime = Runtime::new(library, config).expect("binding-derived profile is valid");
    let source = "$email = \"\"\nroot = Input(\"ignored\", \"Email\", $email)\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let field_path = session.snapshot().field_values()[0].instance_path().clone();
    let changed = session.dispatch(crabui::Command::FieldChange {
        target: field_path,
        value: string("a@b.co"),
    });
    assert!(changed.diagnostics.is_empty(), "{:?}", changed.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("a@b.co"))
    );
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

fn metadata_library() -> ValidatedLibrary {
    let text = load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    let form = &mut value["schema"]["$defs"]["Form"]["properties"];
    form["title"] = json!({ "type": "string" });
    form["submit"] = json!({ "type": "string" });
    value["components"]["Form"]["signature"] =
        json!("Form(name: string, children: any[], title?: string, submit?: string)");
    LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

#[test]
fn form_descriptors_expose_profile_declared_title_and_submit_metadata() {
    let library = metadata_library();
    let profile = RuntimeProfile::new()
        .with_form(
            FormComponentProfile::new("Form", "name")
                .with_title_prop("title")
                .with_submit_prop("submit"),
        )
        .with_field(FieldComponentProfile::from_binding(
            "Input", "value", "text",
        ));
    let mut config = RuntimeConfig::default();
    config.profile = profile;
    let runtime = Runtime::new(library, config).expect("profile with form metadata is valid");

    let source = r#"$email = ""
root = Form("signup", [Input("ignored", "Email", $email)], "Sign up", "Create")
"#;
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let forms = session.snapshot().forms();
    assert_eq!(forms.len(), 1, "{forms:?}");
    assert_eq!(forms[0].name(), "signup");
    assert_eq!(forms[0].title(), Some("Sign up"));
    assert_eq!(forms[0].submit(), Some("Create"));
    assert_eq!(forms[0].action_prop(), None);
    assert!(!forms[0].has_action());
}

#[test]
fn form_metadata_props_are_validated_against_the_library() {
    let library = load_validated_library();
    let runtime_with = |form: FormComponentProfile| {
        let mut config = RuntimeConfig::default();
        config.profile = RuntimeProfile::new().with_form(form);
        Runtime::new(library.clone(), config)
    };

    let error = runtime_with(FormComponentProfile::new("Form", "name").with_title_prop("missing"))
        .expect_err("missing title prop");
    assert_eq!(error.code(), "unknown-prop");
    assert_eq!(error.prop(), Some("missing"));

    let error = runtime_with(FormComponentProfile::new("Form", "name").with_submit_prop("missing"))
        .expect_err("missing submit prop");
    assert_eq!(error.code(), "unknown-prop");
    assert_eq!(error.prop(), Some("missing"));

    let runtime_with_field = |field: FieldComponentProfile| {
        let mut config = RuntimeConfig::default();
        config.profile = RuntimeProfile::new().with_field(field);
        Runtime::new(library.clone(), config)
    };
    let error = runtime_with_field(
        FieldComponentProfile::new("Input", "name", "value", "text").with_label_prop("missing"),
    )
    .expect_err("missing label prop");
    assert_eq!(error.code(), "unknown-prop");
    assert_eq!(error.prop(), Some("missing"));
    let error = runtime_with_field(
        FieldComponentProfile::new("Input", "name", "value", "text").with_options_prop("missing"),
    )
    .expect_err("missing options prop");
    assert_eq!(error.code(), "unknown-prop");
    assert_eq!(error.prop(), Some("missing"));
}

#[test]
fn reference_profile_descriptors_keep_optional_metadata_absent() {
    let profile = RuntimeProfile::reference();
    let form_profile = profile
        .form_component("Form")
        .expect("reference form profile");
    assert_eq!(form_profile.title_prop(), None);
    assert_eq!(form_profile.submit_prop(), None);
    let field_profile = profile
        .field_component("Input")
        .expect("reference field profile");
    assert!(!field_profile.name_from_binding());

    let library = load_validated_library();
    let mut config = RuntimeConfig::default();
    config.profile = profile;
    let runtime = Runtime::new(library, config).expect("reference profile remains valid");
    let source =
        "$email = \"\"\nroot = Form(\"contact\", [Input(\"emailField\", \"Email\", $email)])\n";
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let form = &session.snapshot().forms()[0];
    assert_eq!(form.name(), "contact");
    assert_eq!(form.title(), None);
    assert_eq!(form.submit(), None);
    let field = &form.fields()[0];
    assert_eq!(field.name(), "emailField");
    assert_eq!(field.target_variable(), Some("$email"));
    assert_eq!(field.label(), None);
    assert_eq!(field.options(), None);
}

fn numeric_binding_library() -> ValidatedLibrary {
    let text = load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    value["schema"]["$defs"]["Input"]["properties"]["value"] = json!({ "type": "number" });
    value["components"]["Input"]["signature"] =
        json!("Input(name: string, placeholder?: string, value?: $binding<number>, rules?: {})");
    LibrarySpec::from_json_value(value)
        .expect("numeric-binding library spec")
        .validate()
        .expect("valid numeric-binding library")
}

#[test]
fn binding_derived_numeric_field_accepts_state_binding() {
    let library = numeric_binding_library();
    let profile = RuntimeProfile::new()
        .with_form_component("Form", "name")
        .with_field(
            FieldComponentProfile::from_binding("Input", "value", "number")
                .with_label_prop("placeholder"),
        );
    let mut config = RuntimeConfig::default();
    config.profile = profile;
    let runtime = Runtime::new(library, config).expect("numeric field profile is valid");

    let source = "$count = 3\nroot = Form(\"counter\", [Input(\"ignored\", \"Count\", $count)])\n";
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let forms = session.snapshot().forms();
    assert_eq!(forms.len(), 1, "{forms:?}");
    assert_eq!(forms[0].name(), "counter");
    let field = &forms[0].fields()[0];
    assert_eq!(field.name(), "count");
    assert_eq!(field.target_variable(), Some("$count"));
    assert!(field.binding());
    assert_eq!(field.component_type(), "number");
    assert_eq!(field.label(), Some("Count"));
    assert_eq!(
        session.snapshot().field_values()[0].value(),
        &crabui::Value::Number(crabui::Number::new(3.0).expect("finite"))
    );
}
