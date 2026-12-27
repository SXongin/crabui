//! Public-API tests for the Feishu runtime profile and form descriptors.

use crabui_channel_feishu::{
    PersistedMessageState, Runtime, RuntimeConfig, RuntimeProfile, Value, feishu_library,
    feishu_profile,
};

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

type FieldSummary<'a> = (
    &'a str,
    &'a str,
    bool,
    bool,
    Option<&'a str>,
    Option<&'a str>,
);

#[test]
fn feishu_profile_maps_form_and_all_five_field_components() {
    let profile = feishu_profile();

    let form = profile
        .form_component("Form")
        .expect("Feishu profile must map Form");
    assert_eq!(form.component(), "Form");
    assert_eq!(form.name_prop(), "title");
    assert_eq!(form.title_prop(), Some("title"));
    assert_eq!(form.submit_prop(), Some("submit"));
    assert_eq!(form.action_prop(), Some("action"));

    let field_summaries: Vec<FieldSummary<'_>> = profile
        .fields()
        .iter()
        .map(|field| {
            (
                field.component(),
                field.component_type(),
                field.bindable(),
                field.name_from_binding(),
                field.label_prop(),
                field.options_prop(),
            )
        })
        .collect();
    assert_eq!(
        field_summaries,
        [
            ("TextInput", "text", true, true, Some("label"), None),
            ("TextArea", "textarea", true, true, Some("label"), None),
            ("NumberInput", "number", true, true, Some("label"), None),
            (
                "Select",
                "select",
                true,
                true,
                Some("name"),
                Some("options")
            ),
            ("DatePicker", "date", true, true, Some("label"), None),
        ]
    );
    for field in profile.fields() {
        assert_eq!(field.value_prop(), "value", "{}", field.component());
        assert_eq!(field.rules_prop(), None, "{}", field.component());
        assert_eq!(field.name_prop(), "", "{}", field.component());
    }
    assert_eq!(profile.triggers().len(), 1);
    assert_eq!(profile.trigger_action("Button"), Some("action"));
    assert_eq!(profile, feishu_profile());
    assert_eq!(RuntimeProfile::default(), RuntimeProfile::new());
}

#[test]
fn feishu_runtime_exposes_form_and_field_descriptors() {
    let library = feishu_library()
        .validate()
        .expect("Feishu library must validate");
    let runtime = Runtime::new(
        library,
        RuntimeConfig::default().with_profile(feishu_profile()),
    )
    .expect("Feishu runtime must construct");

    let source = r#"$title = ""
$desc = ""
$points = 3
$team = "core"
$due = "2026-08-01"
$saved = "no"
root = Root([frm])
frm = Form("New issue", "Create", [TextInput("Title", $title), TextArea("Description", $desc), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")]), DatePicker("Due", $due)], Action([@Set($saved, "yes")]))
"#;
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let forms = session.snapshot().forms();
    assert_eq!(forms.len(), 1, "{forms:?}");
    let form = &forms[0];
    assert_eq!(form.instance_path().as_str(), "root.children[0]");
    assert_eq!(form.name(), "New issue");
    assert_eq!(form.title(), Some("New issue"));
    assert_eq!(form.submit(), Some("Create"));
    assert_eq!(form.action_prop(), Some("action"));
    assert!(form.has_action());

    let fields = form.fields();
    assert_eq!(fields.len(), 5, "{fields:?}");
    let expected = [
        ("title", "$title", "text", "Title"),
        ("desc", "$desc", "textarea", "Description"),
        ("points", "$points", "number", "Points"),
        ("team", "$team", "select", "team"),
        ("due", "$due", "date", "Due"),
    ];
    for (field, (name, target, component_type, label)) in fields.iter().zip(expected) {
        assert_eq!(field.name(), name);
        assert_eq!(field.target_variable(), Some(target));
        assert!(field.binding());
        assert_eq!(field.component_type(), component_type);
        assert_eq!(field.label(), Some(label));
    }
    assert!(fields[0].options().is_none());
    assert!(fields[1].options().is_none());
    assert!(fields[2].options().is_none());
    assert!(fields[4].options().is_none());

    let options = fields[3].options().expect("Select options metadata");
    let Value::Array(options) = options else {
        panic!("expected option array, got {options:?}");
    };
    assert_eq!(options.len(), 2, "{options:?}");
    let first = match &options[0] {
        Value::Object(entry) => entry,
        other => panic!("expected option object, got {other:?}"),
    };
    assert_eq!(first.keys().collect::<Vec<_>>(), ["value", "label"]);
    assert_eq!(first.get("value"), Some(&string("core")));
    assert_eq!(first.get("label"), Some(&string("Core")));
    let second = match &options[1] {
        Value::Object(entry) => entry,
        other => panic!("expected option object, got {other:?}"),
    };
    assert_eq!(second.get("value"), Some(&string("web")));
    assert_eq!(second.get("label"), Some(&string("Web")));
}
