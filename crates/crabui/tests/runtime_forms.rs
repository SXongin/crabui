//! Public-API tests for runtime forms, field validation, submission, and
//! validation gating.

#[allow(dead_code)]
mod common;

use common::{load_library_text, load_validated_library};
use crabui::{
    Command, FieldComponentProfile, FormSpec, HostEffect, InstancePath, LibrarySpec, Node,
    PersistedMessageState, Runtime, RuntimeConfig, RuntimeMode, RuntimeProfile, ToolCatalog,
    ToolKind, ToolOutcome, ValidatedLibrary, Value,
};

fn reference_runtime() -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    Runtime::new(load_validated_library(), config).expect("valid runtime")
}

fn reference_runtime_with_tools(tools: &[&str]) -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(tools.iter().copied());
    Runtime::new(load_validated_library(), config).expect("valid runtime")
}

fn target(path: &str) -> InstancePath {
    path.parse().expect("valid instance path")
}

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn form<'a>(forms: &'a [FormSpec], name: &str) -> &'a FormSpec {
    forms
        .iter()
        .find(|form| form.name() == name)
        .unwrap_or_else(|| panic!("missing form {name:?}"))
}

fn field_path_in(form: &FormSpec, name: &str) -> InstancePath {
    form.fields()
        .iter()
        .find(|field| field.name() == name)
        .unwrap_or_else(|| panic!("missing field {name:?} in form {:?}", form.name()))
        .instance_path()
        .clone()
}

#[test]
fn form_scopes_nest_and_expose_descriptors_for_inline_and_each_instances() {
    let runtime = reference_runtime();
    let source = r#"$email = ""
$inner = ""
$page = ""
$items = ["a", "b"]
root = Stack([contact, pageField, list])
contact = Form("contact", [emailField, inner])
emailField = Input("email", "Email", $email)
inner = Form("inner", [innerField])
innerField = Input("inner", "Inner", $inner)
pageField = Input("email", "Page", $page)
list = Stack(@Each($items, "item", Form(item, [Input("note", "Note", item)])))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let forms = session.snapshot().forms().to_vec();
    assert_eq!(forms.len(), 4, "{forms:?}");
    let contact = form(&forms, "contact");
    let inner = form(&forms, "inner");
    let each_a = form(&forms, "a");
    let each_b = form(&forms, "b");
    assert_eq!(contact.instance_path().as_str(), "root.children[0]");
    assert_eq!(
        inner.instance_path().as_str(),
        "root.children[0].children[1]"
    );
    assert_ne!(each_a.instance_path(), each_b.instance_path());

    assert_eq!(
        contact
            .fields()
            .iter()
            .map(|field| field.name())
            .collect::<Vec<_>>(),
        ["email"]
    );
    assert_eq!(
        inner
            .fields()
            .iter()
            .map(|field| field.name())
            .collect::<Vec<_>>(),
        ["inner"]
    );
    assert_eq!(each_a.fields()[0].name(), "note");
    assert_eq!(each_b.fields()[0].name(), "note");

    let email = &contact.fields()[0];
    assert_eq!(email.target_variable(), Some("$email"));
    assert!(email.binding());
    assert_eq!(email.component_type(), "input");
    let inner_field = &inner.fields()[0];
    assert_eq!(inner_field.target_variable(), Some("$inner"));
    assert!(inner_field.binding());
    let note = &each_a.fields()[0];
    assert_eq!(note.target_variable(), None);
    assert!(!note.binding());
    assert_eq!(note.component_type(), "input");

    assert_eq!(contact.action_prop(), None);
    assert!(!contact.has_action());

    let fields_at_open = session.snapshot().field_values().to_vec();
    assert_eq!(fields_at_open.len(), 5);

    let contact_email = field_path_in(contact, "email");
    let changed = session.dispatch(Command::FieldChange {
        target: contact_email.clone(),
        value: string("a@b.co"),
    });
    assert_eq!(changed.revision, 1);
    assert!(changed.diagnostics.is_empty(), "{:?}", changed.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("a@b.co"))
    );

    let page_field = session
        .snapshot()
        .field_values()
        .iter()
        .find(|field| field.instance_path().as_str() == "root.children[1]")
        .expect("page field")
        .instance_path()
        .clone();
    let page_changed = session.dispatch(Command::FieldChange {
        target: page_field,
        value: string("page@x.co"),
    });
    assert_eq!(page_changed.revision, 2);
    assert_eq!(
        session.snapshot().state().get("$page"),
        Some(&string("page@x.co"))
    );
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("a@b.co"))
    );

    let each_a_note = field_path_in(each_a, "note");
    let each_b_note = field_path_in(each_b, "note");
    assert_ne!(each_a_note, each_b_note);
    let changed_a = session.dispatch(Command::FieldChange {
        target: each_a_note.clone(),
        value: string("only a"),
    });
    assert_eq!(changed_a.revision, 3);
    let snapshot = session.snapshot();
    let value_at = |path: &InstancePath| {
        snapshot
            .field_values()
            .iter()
            .find(|field| field.instance_path() == path)
            .and_then(|field| {
                field
                    .instance_path()
                    .as_str()
                    .contains("children[2]")
                    .then_some(field.value())
            })
            .cloned()
    };
    assert_eq!(value_at(&each_a_note), Some(string("only a")));
    assert_eq!(value_at(&each_b_note), Some(string("b")));

    let submitted_b = session.dispatch(Command::SubmitForm {
        form: each_b.instance_path().clone(),
        patch: object(vec![
            ("note", string("submitted b")),
            ("extra", string("ignored")),
        ]),
    });
    assert_eq!(submitted_b.revision, 4);
    assert!(
        submitted_b.diagnostics.is_empty(),
        "{:?}",
        submitted_b.diagnostics
    );
    let snapshot = session.snapshot();
    let value_at = |path: &InstancePath| {
        snapshot
            .field_values()
            .iter()
            .find(|field| field.instance_path() == path)
            .map(|field| field.value().clone())
    };
    assert_eq!(value_at(&each_a_note), Some(string("only a")));
    assert_eq!(value_at(&each_b_note), Some(string("submitted b")));

    // Reordering the fields inside the same form changes their component
    // instance paths but keeps the (form instance path, field name) slot.
    let edited = session.apply_edit("contact = Form(\"contact\", [inner, emailField])\n");
    assert_eq!(edited.mode, crabui::RuntimeMode::Ready);
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("a@b.co"))
    );
    let contact = form(session.snapshot().forms(), "contact");
    let moved_email = field_path_in(contact, "email");
    assert_ne!(moved_email, contact_email);
    let moved_value = session
        .snapshot()
        .field_values()
        .iter()
        .find(|field| field.instance_path() == &moved_email)
        .expect("moved email field")
        .value()
        .clone();
    assert_eq!(moved_value, string("a@b.co"));

    // Persisted state restores form field values across a fresh Ready reopen.
    let persisted = session.persisted_state();
    let json = serde_json::to_string(&persisted).expect("serialize persisted state");
    let restored: PersistedMessageState =
        serde_json::from_str(&json).expect("deserialize persisted state");
    let (reopened, outcome) = runtime.ready(source, restored);
    assert_eq!(outcome.revision, 0);
    let reopened_contact = form(reopened.snapshot().forms(), "contact");
    let reopened_email = field_path_in(reopened_contact, "email");
    let reopened_value = reopened
        .snapshot()
        .field_values()
        .iter()
        .find(|field| field.instance_path() == &reopened_email)
        .expect("reopened email")
        .value()
        .clone();
    assert_eq!(reopened_value, string("a@b.co"));
}

#[test]
fn field_validation_reports_first_failing_rule_and_ignores_malformed_rules() {
    let runtime = reference_runtime();
    let source = r#"root = Stack([Form("signup", [email, score, code, loose]), pageBad])
email = Input("email", "Email", "nope", {required: true, email: true, maxLength: 2})
score = Input("score", "Score", "4", {min: 5, max: 10})
code = Input("code", "Code", "AB123", {minLength: 10, pattern: "^[A-Z]+$"})
loose = Input("loose", "Loose", "anything", {required: "yes", maxLength: -1, pattern: 42, mystery: true})
pageBad = Input("pageBad", "Page", "", {required: true})
"#;
    let (session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let issues = session.snapshot().field_issues();
    let summary = issues
        .iter()
        .map(|issue| (issue.field(), issue.rule().name()))
        .collect::<Vec<_>>();
    assert_eq!(
        summary,
        [
            ("email", "email"),
            ("score", "min"),
            ("code", "minLength"),
            ("pageBad", "required"),
        ]
    );
    for issue in issues {
        assert!(!issue.message().is_empty());
        assert_eq!(issue.rule_name(), issue.rule().name());
    }
    assert_eq!(session.snapshot().validation_issues(), issues);

    let mut restricted = RuntimeConfig::default();
    restricted.profile = RuntimeProfile::reference();
    restricted.limits = crabui::Limits::default().with_max_regex_pattern_bytes(4);
    let restricted_runtime =
        Runtime::new(load_validated_library(), restricted).expect("valid runtime");
    let (restricted_session, _) = restricted_runtime.ready(
        "root = Form(\"f\", [code])\ncode = Input(\"code\", \"Code\", \"AB\", {pattern: \"^[A-Z]+$\"})\n",
        PersistedMessageState::default(),
    );
    let issues = restricted_session.snapshot().field_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].field(), "code");
    assert_eq!(issues[0].rule().name(), "pattern");
}

fn button_path_by_label(session: &crabui::Session, label: &str) -> InstancePath {
    fn walk(node: &crabui::Node, label: &str) -> Option<InstancePath> {
        match node {
            crabui::Node::Component(component) => {
                if component.component() == "Button"
                    && matches!(component.prop("label"), Some(crabui::Node::Value(Value::String(text))) if text == label)
                {
                    return Some(component.path().clone());
                }
                for prop in component.props() {
                    if let Some(found) = walk(prop.value(), label) {
                        return Some(found);
                    }
                }
                None
            }
            crabui::Node::Array(items) => items.iter().find_map(|item| walk(item, label)),
            crabui::Node::Object(entries) => {
                entries.iter().find_map(|(_, value)| walk(value, label))
            }
            crabui::Node::Action(action) => action
                .calls()
                .iter()
                .find_map(|call| call.args().iter().find_map(|arg| walk(arg, label))),
            _ => None,
        }
    }
    let root = session
        .snapshot()
        .evaluated_tree()
        .root()
        .expect("root component");
    walk(root, label).unwrap_or_else(|| panic!("missing button {label:?}"))
}

#[test]
fn form_scoped_events_carry_nearest_form_name_and_fields_only() {
    let runtime = reference_runtime();
    let source = r#"$note = "old"
$status = ""
$inner = ""
root = Stack([pageField, ticket, pageSend])
pageField = Input("note", "Note", $note)
ticket = Form("ticket", [statusField, nested, ticketSend])
statusField = Input("status", "Status", $status)
nested = Form("inner", [innerField, innerSend])
innerField = Input("inner", "Inner", $inner)
innerSend = Button("Inner", @ToAssistant("Inner"))
ticketSend = Button("Close", Action([@Set($note, "new"), @ToAssistant("Ticket closed")]))
pageSend = Button("Page", @ToAssistant("Page"))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let ticket = form(session.snapshot().forms(), "ticket").clone();
    let nested = form(session.snapshot().forms(), "inner").clone();
    let page_field = target("root.children[0]");

    for (field, value) in [
        (page_field, "rush"),
        (field_path_in(&ticket, "status"), "closed"),
        (field_path_in(&nested, "inner"), "deep"),
    ] {
        let outcome = session.dispatch(Command::FieldChange {
            target: field,
            value: string(value),
        });
        assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
    }

    let inner_send = button_path_by_label(&session, "Inner");
    let inner_outcome = session.dispatch(Command::TriggerAction {
        component: inner_send,
    });
    assert_eq!(inner_outcome.events.len(), 1);
    let inner_event = &inner_outcome.events[0];
    assert_eq!(inner_event.form_name(), Some("inner"));
    assert_eq!(
        inner_event.form_state().keys().collect::<Vec<_>>(),
        ["inner"]
    );
    let inner_entry = match inner_event.form_state().get("inner") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected field entry, got {other:?}"),
    };
    assert_eq!(inner_entry.get("value"), Some(&string("deep")));
    assert_eq!(inner_entry.get("componentType"), Some(&string("input")));

    let close = button_path_by_label(&session, "Close");
    let ticket_outcome = session.dispatch(Command::TriggerAction { component: close });
    assert_eq!(ticket_outcome.events.len(), 1);
    let ticket_event = &ticket_outcome.events[0];
    assert_eq!(
        ticket_event.kind(),
        &crabui::HostEventKind::ContinueConversation {
            message: "Ticket closed".to_owned(),
            context: None,
        }
    );
    assert_eq!(ticket_event.form_name(), Some("ticket"));
    assert_eq!(
        ticket_event.form_state().keys().collect::<Vec<_>>(),
        ["status"],
        "form-scoped events carry only the nearest form's fields"
    );
    let status_entry = match ticket_event.form_state().get("status") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected field entry, got {other:?}"),
    };
    assert_eq!(status_entry.get("value"), Some(&string("closed")));
    assert_eq!(status_entry.get("componentType"), Some(&string("input")));
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("new"))
    );

    let page_send = button_path_by_label(&session, "Page");
    let page_outcome = session.dispatch(Command::TriggerAction {
        component: page_send,
    });
    assert_eq!(page_outcome.events.len(), 1);
    let page_event = &page_outcome.events[0];
    assert_eq!(page_event.form_name(), None);
    assert_eq!(page_event.form_state().get("$note"), Some(&string("new")));
    assert_eq!(
        page_event.form_state().get("$status"),
        Some(&string("closed"))
    );
    assert_eq!(
        page_event.form_state().keys().collect::<Vec<_>>(),
        ["$note", "$status", "$inner", "note"],
        "page-level events keep page state plus page-level fields only"
    );
    let note_entry = match page_event.form_state().get("note") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected page field entry, got {other:?}"),
    };
    assert_eq!(note_entry.get("value"), Some(&string("new")));
    assert_eq!(note_entry.get("componentType"), Some(&string("input")));
}

#[test]
fn form_events_project_conditional_fields_and_names_after_set_and_reset_in_plan() {
    let runtime = reference_runtime();
    let source = r#"$show = true
$old = "old value"
$new = ""
root = Stack([ticket])
ticket = Form($show ? "oldForm" : "newForm", [$show ? oldField : newField, send])
oldField = Input("oldField", "Old", $old)
newField = Input("newField", "New", $new)
send = Button("Send", Action([@Set($show, false), @Set($new, "fresh"), @ToAssistant("after set"), @Reset($show), @ToAssistant("after reset")]))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let send = button_path_by_label(&session, "Send");
    let outcome = session.dispatch(Command::TriggerAction { component: send });
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
    assert_eq!(outcome.events.len(), 2);

    let after_set = &outcome.events[0];
    assert_eq!(after_set.form_name(), Some("newForm"));
    assert_eq!(
        after_set.form_state().keys().collect::<Vec<_>>(),
        ["newField"]
    );
    let new_entry = match after_set.form_state().get("newField") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected field entry, got {other:?}"),
    };
    assert_eq!(new_entry.get("value"), Some(&string("fresh")));
    assert_eq!(new_entry.get("componentType"), Some(&string("input")));

    let after_reset = &outcome.events[1];
    assert_eq!(after_reset.form_name(), Some("oldForm"));
    assert_eq!(
        after_reset.form_state().keys().collect::<Vec<_>>(),
        ["oldField"]
    );
    let old_entry = match after_reset.form_state().get("oldField") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected field entry, got {other:?}"),
    };
    assert_eq!(old_entry.get("value"), Some(&string("old value")));
    assert_eq!(old_entry.get("componentType"), Some(&string("input")));
}

#[test]
fn page_events_project_conditional_fields_after_set_in_plan() {
    let runtime = reference_runtime();
    let source = r#"$show = true
$old = "old value"
$new = ""
root = Stack([$show ? oldField : newField, send])
oldField = Input("oldField", "Old", $old)
newField = Input("newField", "New", $new)
send = Button("Send", Action([@Set($show, false), @Set($new, "fresh"), @ToAssistant("after set")]))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let send = button_path_by_label(&session, "Send");
    let outcome = session.dispatch(Command::TriggerAction { component: send });
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
    assert_eq!(outcome.events.len(), 1);
    let event = &outcome.events[0];
    assert_eq!(event.form_name(), None);
    assert_eq!(
        event.form_state().keys().collect::<Vec<_>>(),
        ["$show", "$old", "$new", "newField"]
    );
    let new_entry = match event.form_state().get("newField") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected field entry, got {other:?}"),
    };
    assert_eq!(new_entry.get("value"), Some(&string("fresh")));
}

#[test]
fn page_event_plain_state_takes_precedence_over_colliding_field_name() {
    let runtime = reference_runtime();
    let source = r#"$x = "state"
$other = "plain"
root = Stack([collision, other, send, ticket])
collision = Input("$x", "Collision", $x)
other = Input("other", "Other", $other)
send = Button("Send", @ToAssistant("page"))
ticket = Form("ticket", [formField, formSend])
formField = Input("$x", "FormCollision", $x)
formSend = Button("FormSend", @ToAssistant("form"))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let send = button_path_by_label(&session, "Send");
    let page_outcome = session.dispatch(Command::TriggerAction { component: send });
    assert!(
        page_outcome.diagnostics.is_empty(),
        "{:?}",
        page_outcome.diagnostics
    );
    assert_eq!(page_outcome.events.len(), 1);
    let page_event = &page_outcome.events[0];
    assert_eq!(page_event.form_name(), None);
    assert_eq!(
        page_event.form_state().keys().collect::<Vec<_>>(),
        ["$x", "$other", "other"],
        "a colliding page field must not replace its plain $variable state entry"
    );
    assert_eq!(page_event.form_state().get("$x"), Some(&string("state")));
    let other_entry = match page_event.form_state().get("other") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected page field entry, got {other:?}"),
    };
    assert_eq!(other_entry.get("value"), Some(&string("plain")));
    assert_eq!(other_entry.get("componentType"), Some(&string("input")));

    let form_send = button_path_by_label(&session, "FormSend");
    let form_outcome = session.dispatch(Command::TriggerAction {
        component: form_send,
    });
    assert!(
        form_outcome.diagnostics.is_empty(),
        "{:?}",
        form_outcome.diagnostics
    );
    assert_eq!(form_outcome.events.len(), 1);
    let form_event = &form_outcome.events[0];
    assert_eq!(form_event.form_name(), Some("ticket"));
    assert_eq!(
        form_event.form_state().keys().collect::<Vec<_>>(),
        ["$x"],
        "form-scoped events still project a field named like a state variable"
    );
    let form_entry = match form_event.form_state().get("$x") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected form field entry, got {other:?}"),
    };
    assert_eq!(form_entry.get("value"), Some(&string("state")));
    assert_eq!(form_entry.get("componentType"), Some(&string("input")));
}

fn form_action_runtime_with_descriptor() -> Runtime {
    let profile = RuntimeProfile::new()
        .with_form_component_action("Form", "name", "action")
        .with_field(
            FieldComponentProfile::new("Input", "name", "value", "input").with_rules_prop("rules"),
        )
        .with_trigger_action("Button", "action");
    form_action_runtime(profile)
}

fn object(entries: Vec<(&str, Value)>) -> crabui::Object {
    let mut object = crabui::Object::with_capacity(entries.len());
    for (key, value) in entries {
        object.insert(key, value);
    }
    object
}

#[test]
fn submit_form_synchronizes_sibling_bound_field_slots_across_source_replacement() {
    let runtime = reference_runtime();
    let source = r#"$query = ""
root = Stack([searchForm, Text($query)])
searchForm = Form("search", [primary, alias])
primary = Input("primary", "Primary", $query)
alias = Input("alias", "Alias", $query)
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let form_path = form(session.snapshot().forms(), "search")
        .instance_path()
        .clone();

    let submitted = session.dispatch(Command::SubmitForm {
        form: form_path,
        patch: object(vec![("primary", string("typed"))]),
    });
    assert_eq!(submitted.mode, RuntimeMode::Ready);
    assert_eq!(submitted.revision, 1);
    assert!(
        submitted.diagnostics.is_empty(),
        "{:?}",
        submitted.diagnostics
    );
    assert!(submitted.effects.is_empty());
    assert_eq!(
        session.snapshot().state().get("$query"),
        Some(&string("typed"))
    );
    let fields = session.snapshot().field_values();
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].name(), "primary");
    assert_eq!(fields[1].name(), "alias");
    assert_eq!(fields[0].value(), &string("typed"));
    assert_eq!(
        fields[1].value(),
        &string("typed"),
        "the sibling's persisted slot must mirror the shared state"
    );

    let replaced = session.replace_source(
        r#"$query = "other"
root = Stack([searchForm, Text($query)])
searchForm = Form("search", [primary, alias])
primary = Input("primary", "Primary", $query)
alias = Input("alias", "Alias", "fallback")
"#,
    );
    assert_eq!(replaced.revision, 2);
    assert_eq!(
        session.snapshot().state().get("$query"),
        Some(&string("typed"))
    );
    let fields = session.snapshot().field_values();
    assert_eq!(fields[0].name(), "primary");
    assert_eq!(fields[1].name(), "alias");
    assert_eq!(fields[0].value(), &string("typed"));
    assert_eq!(
        fields[1].value(),
        &string("typed"),
        "dropping the sibling's binding must preserve its displayed value"
    );

    let edited =
        session.apply_edit("primary = Input(\"primary\", \"Primary\", \"primary fallback\")\n");
    assert_eq!(edited.revision, 3);
    let fields = session.snapshot().field_values();
    assert_eq!(
        fields[0].value(),
        &string("typed"),
        "dropping the patched field's binding must preserve its displayed value"
    );
    assert_eq!(fields[1].value(), &string("typed"));
}

#[test]
fn submit_form_synchronizes_cross_form_and_each_bound_field_slots_across_source_replacement() {
    let runtime = reference_runtime();
    let source = r#"$query = ""
$items = ["a", "b"]
root = Stack([firstForm, secondForm, list])
firstForm = Form("first", [firstField])
secondForm = Form("second", [secondField])
firstField = Input("first", "First", $query)
secondField = Input("second", "Second", $query)
list = Stack(@Each($items, "item", Form(item, [Input("note", "Note", $query)])))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let form_path = form(session.snapshot().forms(), "second")
        .instance_path()
        .clone();

    let submitted = session.dispatch(Command::SubmitForm {
        form: form_path,
        patch: object(vec![("second", string("shared"))]),
    });
    assert_eq!(submitted.mode, RuntimeMode::Ready);
    assert_eq!(submitted.revision, 1);
    assert!(
        submitted.diagnostics.is_empty(),
        "{:?}",
        submitted.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$query"),
        Some(&string("shared"))
    );
    let assert_all_bound_fields = |session: &crabui::Session| {
        let fields = session.snapshot().field_values();
        assert_eq!(fields.len(), 4, "{fields:?}");
        let first = fields
            .iter()
            .find(|field| field.name() == "first")
            .expect("first field");
        let second = fields
            .iter()
            .find(|field| field.name() == "second")
            .expect("second field");
        assert_eq!(first.value(), &string("shared"));
        assert_eq!(second.value(), &string("shared"));
        let notes: Vec<_> = fields
            .iter()
            .filter(|field| field.name() == "note")
            .collect();
        assert_eq!(notes.len(), 2);
        for note in notes {
            assert_eq!(
                note.value(),
                &string("shared"),
                "the @Each field slot must mirror the shared state"
            );
        }
    };
    assert_all_bound_fields(&session);

    let replaced = session.replace_source(
        r#"$query = "other"
$items = ["a", "b"]
root = Stack([firstForm, secondForm, list])
firstForm = Form("first", [firstField])
secondForm = Form("second", [secondField])
firstField = Input("first", "First", "first fallback")
secondField = Input("second", "Second", $query)
list = Stack(@Each($items, "item", Form(item, [Input("note", "Note", "note fallback")])))
"#,
    );
    assert_eq!(replaced.revision, 2);
    assert_eq!(
        session.snapshot().state().get("$query"),
        Some(&string("shared"))
    );
    assert_all_bound_fields(&session);

    let edited =
        session.apply_edit("secondField = Input(\"second\", \"Second\", \"second fallback\")\n");
    assert_eq!(edited.revision, 3);
    assert_all_bound_fields(&session);
}

#[test]
fn submit_form_stores_patch_runs_descriptor_action_only_when_valid_and_persists() {
    let runtime = form_action_runtime_with_descriptor();
    let source = r#"$email = ""
$tier = ""
$submitted = false
root = Stack([signup])
signup = Form("signup", [emailField, tierField], Action([@Set($submitted, true), @ToAssistant("Submitted")]))
emailField = Input("email", "Email", $email, {required: true, email: true})
tierField = Input("tier", "Tier", $tier)
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let descriptor = form(session.snapshot().forms(), "signup").clone();
    assert_eq!(descriptor.action_prop(), Some("action"));
    assert!(descriptor.has_action());
    let form_path = descriptor.instance_path().clone();
    assert_eq!(form_path.as_str(), "root.children[0]");

    let invalid = session.dispatch(Command::SubmitForm {
        form: form_path.clone(),
        patch: object(vec![
            ("email", string("bad")),
            ("tier", string("gold")),
            ("unknown", string("ignored")),
        ]),
    });
    assert_eq!(invalid.mode, RuntimeMode::Ready);
    assert_eq!(invalid.revision, 1);
    assert!(invalid.effects.is_empty());
    assert!(invalid.events.is_empty());
    assert_eq!(invalid.diagnostics.len(), 1, "{:?}", invalid.diagnostics);
    let diagnostic = &invalid.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Runtime);
    assert_eq!(diagnostic.code(), "validation-failed");
    assert_eq!(diagnostic.path(), Some(form_path.as_str()));
    assert!(
        diagnostic
            .hint()
            .is_some_and(|hint| hint.contains("email") && !hint.contains("tier")),
        "{:?}",
        diagnostic.hint()
    );
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("bad"))
    );
    assert_eq!(
        session.snapshot().state().get("$tier"),
        Some(&string("gold"))
    );
    assert_eq!(
        session.snapshot().state().get("$submitted"),
        Some(&Value::Bool(false))
    );
    let issues = session.snapshot().field_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].field(), "email");
    assert_eq!(issues[0].rule().name(), "email");

    let valid = session.dispatch(Command::SubmitForm {
        form: form_path,
        patch: object(vec![("email", string("a@b.co"))]),
    });
    assert_eq!(valid.revision, 2);
    assert!(valid.diagnostics.is_empty(), "{:?}", valid.diagnostics);
    assert_eq!(valid.effects.len(), 0);
    assert_eq!(valid.events.len(), 1);
    let event = &valid.events[0];
    assert_eq!(
        event.kind(),
        &crabui::HostEventKind::ContinueConversation {
            message: "Submitted".to_owned(),
            context: None,
        }
    );
    assert_eq!(event.form_name(), Some("signup"));
    assert_eq!(
        event.form_state().keys().collect::<Vec<_>>(),
        ["email", "tier"]
    );
    assert_eq!(
        session.snapshot().state().get("$submitted"),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("a@b.co"))
    );
    assert_eq!(
        session.snapshot().state().get("$tier"),
        Some(&string("gold"))
    );
    assert!(session.snapshot().field_issues().is_empty());

    let replaced = session.replace_source(
        r#"$email = "other"
$tier = "other"
$submitted = false
root = Stack([signup])
signup = Form("signup", [emailField, tierField], Action([@Set($submitted, true), @ToAssistant("Submitted")]))
emailField = Input("email", "Email", $email, {required: true, email: true})
tierField = Input("tier", "Tier", $tier)
"#,
    );
    assert_eq!(replaced.mode, RuntimeMode::Ready);
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("a@b.co"))
    );
    assert_eq!(
        session.snapshot().state().get("$tier"),
        Some(&string("gold"))
    );
    let persisted = session.persisted_state();
    let restored: PersistedMessageState =
        serde_json::from_str(&serde_json::to_string(&persisted).expect("serialize"))
            .expect("deserialize");
    let (reopened, _) = runtime.ready(source, restored);
    let reopened_fields = reopened.snapshot().field_values();
    assert!(
        reopened_fields
            .iter()
            .any(|field| field.name() == "email" && field.value() == &string("a@b.co"))
    );
    assert!(
        reopened_fields
            .iter()
            .any(|field| field.name() == "tier" && field.value() == &string("gold"))
    );
}

#[test]
fn invalid_submit_commits_validation_diagnostic_in_snapshot_and_delta() {
    let runtime = form_action_runtime_with_descriptor();
    let source = r#"$email = ""
$tier = ""
$submitted = false
root = Stack([signup])
signup = Form("signup", [emailField, tierField], Action([@Set($submitted, true), @ToAssistant("Submitted")]))
emailField = Input("email", "Email", $email, {required: true, email: true})
tierField = Input("tier", "Tier", $tier)
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    assert!(session.snapshot().diagnostics().is_empty());
    let form_path = form(session.snapshot().forms(), "signup")
        .instance_path()
        .clone();

    let invalid = session.dispatch(Command::SubmitForm {
        form: form_path.clone(),
        patch: object(vec![("email", string("bad")), ("tier", string("gold"))]),
    });
    assert_eq!(invalid.mode, RuntimeMode::Ready);
    assert_eq!(invalid.revision, 1);
    assert!(invalid.effects.is_empty(), "{:?}", invalid.effects);
    assert!(invalid.events.is_empty(), "{:?}", invalid.events);
    assert_eq!(invalid.diagnostics.len(), 1, "{:?}", invalid.diagnostics);
    let diagnostic = &invalid.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Runtime);
    assert_eq!(diagnostic.code(), "validation-failed");
    assert_eq!(diagnostic.path(), Some(form_path.as_str()));
    assert!(
        diagnostic
            .hint()
            .is_some_and(|hint| hint.contains("email") && !hint.contains("tier")),
        "{:?}",
        diagnostic.hint()
    );
    let snapshot_diagnostics = session.snapshot().diagnostics();
    assert_eq!(
        snapshot_diagnostics,
        std::slice::from_ref(diagnostic),
        "the committed snapshot exposes the validation-failed runtime diagnostic"
    );
    assert_eq!(
        snapshot_diagnostics
            .iter()
            .filter(|entry| entry.code() == "validation-failed")
            .count(),
        1,
        "validation-failed must not be duplicated: {snapshot_diagnostics:?}"
    );
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("bad"))
    );
    assert_eq!(
        session.snapshot().state().get("$tier"),
        Some(&string("gold"))
    );
    let issues = session.snapshot().field_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].field(), "email");

    let persisted = session.persisted_state();
    let restored: PersistedMessageState =
        serde_json::from_str(&serde_json::to_string(&persisted).expect("serialize"))
            .expect("deserialize");
    let (reopened, reopened_outcome) = runtime.ready(source, restored);
    assert!(
        reopened_outcome.diagnostics.is_empty(),
        "{:?}",
        reopened_outcome.diagnostics
    );
    assert_eq!(
        reopened.snapshot().state().get("$email"),
        Some(&string("bad"))
    );
    assert_eq!(reopened.snapshot().field_issues().len(), 1);
    assert!(
        reopened
            .snapshot()
            .diagnostics()
            .iter()
            .all(|entry| entry.code() != "validation-failed"),
        "validation diagnostics stay ephemeral across reopen: {:?}",
        reopened.snapshot().diagnostics()
    );

    let valid = session.dispatch(Command::SubmitForm {
        form: form_path,
        patch: object(vec![("email", string("a@b.co"))]),
    });
    assert_eq!(valid.revision, 2);
    assert!(valid.diagnostics.is_empty(), "{:?}", valid.diagnostics);
    assert!(
        session.snapshot().diagnostics().is_empty(),
        "a valid commit drops the previous validation diagnostic: {:?}",
        session.snapshot().diagnostics()
    );
}

#[test]
fn repeated_invalid_submits_keep_one_snapshot_diagnostic_and_update_changed_fields() {
    let runtime = form_action_runtime_with_descriptor();
    let source = r#"$email = ""
$tier = ""
root = Stack([signup])
signup = Form("signup", [emailField, tierField], Action([@ToAssistant("Submitted")]))
emailField = Input("email", "Email", $email, {required: true, email: true})
tierField = Input("tier", "Tier", $tier, {required: true})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let form_path = form(session.snapshot().forms(), "signup")
        .instance_path()
        .clone();

    let first = session.dispatch(Command::SubmitForm {
        form: form_path.clone(),
        patch: object(vec![("email", string("bad")), ("tier", string("gold"))]),
    });
    assert_eq!(first.revision, 1);
    assert_eq!(first.diagnostics.len(), 1, "{:?}", first.diagnostics);
    assert_eq!(first.diagnostics[0].code(), "validation-failed");
    assert!(
        first.diagnostics[0]
            .hint()
            .is_some_and(|hint| hint.contains("email") && !hint.contains("tier")),
        "{:?}",
        first.diagnostics[0].hint()
    );
    assert_eq!(
        session.snapshot().diagnostics(),
        first.diagnostics.as_slice()
    );

    let repeated = session.dispatch(Command::SubmitForm {
        form: form_path.clone(),
        patch: object(vec![
            ("email", string("still-bad")),
            ("tier", string("gold")),
        ]),
    });
    assert_eq!(repeated.revision, 2);
    assert_eq!(repeated.diagnostics.len(), 1, "{:?}", repeated.diagnostics);
    assert_eq!(repeated.diagnostics[0].code(), "validation-failed");
    let snapshot_diagnostics = session.snapshot().diagnostics();
    assert_eq!(
        snapshot_diagnostics.len(),
        1,
        "repeated invalid submits must not duplicate snapshot diagnostics: {snapshot_diagnostics:?}"
    );
    assert_eq!(snapshot_diagnostics[0].code(), "validation-failed");
    assert_eq!(snapshot_diagnostics[0].hint(), first.diagnostics[0].hint());

    let changed_fields = session.dispatch(Command::SubmitForm {
        form: form_path.clone(),
        patch: object(vec![("email", string("a@b.co")), ("tier", string(""))]),
    });
    assert_eq!(changed_fields.revision, 3);
    assert_eq!(
        changed_fields.diagnostics.len(),
        1,
        "{:?}",
        changed_fields.diagnostics
    );
    let diagnostic = &changed_fields.diagnostics[0];
    assert_eq!(diagnostic.code(), "validation-failed");
    assert!(
        diagnostic
            .hint()
            .is_some_and(|hint| hint.contains("tier") && !hint.contains("email")),
        "{:?}",
        diagnostic.hint()
    );
    assert_eq!(
        session.snapshot().diagnostics(),
        std::slice::from_ref(diagnostic),
        "a changed failing-field set replaces the previous snapshot diagnostic"
    );

    let valid = session.dispatch(Command::SubmitForm {
        form: form_path,
        patch: object(vec![("tier", string("gold"))]),
    });
    assert_eq!(valid.revision, 4);
    assert!(valid.diagnostics.is_empty(), "{:?}", valid.diagnostics);
    assert!(session.snapshot().diagnostics().is_empty());
}

#[test]
fn invalid_submit_validation_diagnostic_orders_after_parser_and_before_query_errors() {
    let runtime = reference_runtime_with_tools(&["listTickets"]);
    let source = r#"$email = ""
root = Stack([signup, broken, Text(tickets.rows[0].title)])
signup = Form("signup", [emailField])
emailField = Input("email", "Email", $email, {required: true, email: true})
broken = Missing("x")
tickets = Query("missingTool", {}, {rows: []})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let open_sources: Vec<_> = open
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.source())
        .collect();
    let last_parser_open = open_sources
        .iter()
        .rposition(|source| *source == crabui::DiagnosticSource::Parser)
        .expect("parser diagnostic");
    let first_query_open = open_sources
        .iter()
        .position(|source| *source == crabui::DiagnosticSource::Query)
        .expect("query diagnostic");
    assert!(
        last_parser_open < first_query_open,
        "parser diagnostics precede query errors: {open_sources:?}"
    );
    let form_path = form(session.snapshot().forms(), "signup")
        .instance_path()
        .clone();

    let invalid = session.dispatch(Command::SubmitForm {
        form: form_path.clone(),
        patch: object(vec![("email", string("bad"))]),
    });
    assert_eq!(invalid.revision, 1);
    assert_eq!(invalid.diagnostics.len(), 1, "{:?}", invalid.diagnostics);
    assert_eq!(invalid.diagnostics[0].code(), "validation-failed");
    let snapshot_diagnostics = session.snapshot().diagnostics();
    let runtime_positions: Vec<_> = snapshot_diagnostics
        .iter()
        .enumerate()
        .filter_map(|(index, diagnostic)| {
            (diagnostic.source() == crabui::DiagnosticSource::Runtime).then_some(index)
        })
        .collect();
    assert_eq!(runtime_positions.len(), 1, "{snapshot_diagnostics:?}");
    let runtime_index = runtime_positions[0];
    assert_eq!(snapshot_diagnostics[runtime_index], invalid.diagnostics[0]);
    assert!(
        snapshot_diagnostics[..runtime_index]
            .iter()
            .all(|diagnostic| diagnostic.source() == crabui::DiagnosticSource::Parser),
        "{snapshot_diagnostics:?}"
    );
    assert!(
        snapshot_diagnostics[runtime_index + 1..]
            .iter()
            .all(|diagnostic| diagnostic.source() == crabui::DiagnosticSource::Query),
        "{snapshot_diagnostics:?}"
    );
    assert_eq!(
        snapshot_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code() == "validation-failed")
            .count(),
        1
    );
}

#[test]
fn invalid_submit_form_bound_to_query_dependency_stores_without_query_effects() {
    let runtime = reference_runtime_with_tools(&["listTickets"]);
    let source = r#"$email = ""
root = Stack([Text($email), signup, Text(tickets.rows[0].title)])
signup = Form("signup", [emailField])
emailField = Input("email", "Email", $email, {required: true, email: true})
tickets = Query("listTickets", {email: $email}, {rows: [{title: "default"}]})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let first_call = open
        .effects
        .iter()
        .find_map(|effect| match effect {
            HostEffect::ToolCall(request) => Some(request),
            HostEffect::Refresh(_) => None,
        })
        .expect("initial query fetch");
    assert_eq!(first_call.kind(), ToolKind::Query);
    assert_eq!(first_call.arguments().get("email"), Some(&string("")));
    let first_request_id = first_call.request_id();
    let resolved = session.dispatch(Command::ResolveTool {
        request_id: first_request_id,
        outcome: ToolOutcome::Success(Value::Object(object(vec![(
            "rows",
            Value::Array(vec![Value::Object(object(vec![("title", string("Real"))]))]),
        )]))),
    });
    assert_eq!(resolved.revision, 1);
    let form_path = form(session.snapshot().forms(), "signup")
        .instance_path()
        .clone();
    let generation_before = session
        .snapshot()
        .query_status("tickets")
        .expect("tickets status")
        .generation();

    let invalid = session.dispatch(Command::SubmitForm {
        form: form_path.clone(),
        patch: object(vec![("email", string("bad"))]),
    });
    assert_eq!(invalid.mode, RuntimeMode::Ready);
    assert_eq!(invalid.revision, 2);
    assert!(invalid.effects.is_empty(), "{:?}", invalid.effects);
    assert!(invalid.events.is_empty(), "{:?}", invalid.events);
    assert_eq!(invalid.diagnostics.len(), 1, "{:?}", invalid.diagnostics);
    let diagnostic = &invalid.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Runtime);
    assert_eq!(diagnostic.code(), "validation-failed");
    assert_eq!(diagnostic.path(), Some(form_path.as_str()));
    assert!(
        diagnostic.hint().is_some_and(|hint| hint.contains("email")),
        "{:?}",
        diagnostic.hint()
    );
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("bad"))
    );
    let issues = session.snapshot().field_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].field(), "email");
    assert_eq!(issues[0].rule().name(), "email");
    assert!(
        session
            .snapshot()
            .field_values()
            .iter()
            .any(|field| { field.name() == "email" && field.value() == &string("bad") }),
        "the invalid patch value is stored in the rendered snapshot"
    );
    let root = session.snapshot().evaluated_tree().root().expect("root");
    let Node::Component(stack) = root else {
        panic!("expected Stack root");
    };
    let first_text = match &stack.children()[0] {
        Node::Component(text) => text.prop("text").cloned(),
        other => panic!("expected Text child, got {other:?}"),
    };
    assert_eq!(first_text, Some(Node::Value(string("bad"))));
    let status = session.snapshot().query_status("tickets").expect("status");
    assert_eq!(status.generation(), generation_before);
    assert!(!status.loading());
    let latest_title = match status.latest_data() {
        Some(Value::Object(data)) => match data.get("rows") {
            Some(Value::Array(rows)) => match rows.first() {
                Some(Value::Object(row)) => row.get("title"),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    assert_eq!(
        latest_title,
        Some(&string("Real")),
        "the invalid submit keeps the previous query result"
    );

    let persisted = session.persisted_state();
    let (reopened, _) = reference_runtime_with_tools(&["listTickets"]).ready(source, persisted);
    assert!(
        reopened
            .snapshot()
            .field_values()
            .iter()
            .any(|field| field.name() == "email" && field.value() == &string("bad")),
        "invalid submit field values persist across reopen"
    );
    assert_eq!(
        reopened.snapshot().state().get("$email"),
        Some(&string("bad"))
    );
    assert_eq!(reopened.snapshot().field_issues().len(), 1);

    let valid = session.dispatch(Command::SubmitForm {
        form: form_path,
        patch: object(vec![("email", string("a@b.co"))]),
    });
    assert_eq!(valid.revision, 3);
    assert!(valid.diagnostics.is_empty(), "{:?}", valid.diagnostics);
    assert!(valid.events.is_empty());
    let calls = valid
        .effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::ToolCall(request) => Some(request),
            HostEffect::Refresh(_) => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1, "{:?}", valid.effects);
    assert_eq!(calls[0].kind(), ToolKind::Query);
    assert_eq!(calls[0].arguments().get("email"), Some(&string("a@b.co")));
    assert_ne!(calls[0].request_id(), first_request_id);
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("a@b.co"))
    );
    assert!(session.snapshot().field_issues().is_empty());
}

#[test]
fn valid_form_without_descriptor_action_stores_and_validates_without_error() {
    let runtime = form_action_runtime_with_descriptor();
    let source = r#"$email = ""
root = Form("plain", [emailField])
emailField = Input("email", "Email", $email, {required: true})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let descriptor = form(session.snapshot().forms(), "plain").clone();
    assert_eq!(descriptor.action_prop(), Some("action"));
    assert!(!descriptor.has_action());
    let form_path = descriptor.instance_path().clone();

    let submitted = session.dispatch(Command::SubmitForm {
        form: form_path,
        patch: object(vec![
            ("email", string("ok@example.com")),
            ("missing", string("x")),
        ]),
    });
    assert_eq!(submitted.revision, 1);
    assert!(
        submitted.diagnostics.is_empty(),
        "{:?}",
        submitted.diagnostics
    );
    assert!(submitted.events.is_empty());
    assert!(submitted.effects.is_empty());
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("ok@example.com"))
    );
    assert!(session.snapshot().field_issues().is_empty());

    let reference = reference_runtime();
    let (mut reference_session, _) = reference.ready(source, PersistedMessageState::default());
    let reference_form = form(reference_session.snapshot().forms(), "plain").clone();
    assert_eq!(reference_form.action_prop(), None);
    assert!(!reference_form.has_action());
    let outcome = reference_session.dispatch(Command::SubmitForm {
        form: reference_form.instance_path().clone(),
        patch: object(vec![("email", string("also@example.com"))]),
    });
    assert_eq!(outcome.revision, 1);
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
    assert!(outcome.events.is_empty());
    assert_eq!(
        reference_session.snapshot().state().get("$email"),
        Some(&string("also@example.com"))
    );
}

#[test]
fn invalid_form_blocks_trigger_action_without_steps_while_page_actions_still_run() {
    let runtime = reference_runtime();
    let source = r#"$email = ""
$runs = 0
$page = ""
root = Stack([pageInput, ticket, pageButton])
pageInput = Input("pageEmail", "Page", $page, {required: true})
ticket = Form("ticket", [emailField, send])
emailField = Input("email", "Email", $email, {required: true})
send = Button("Send", Action([@Set($runs, 1), @ToAssistant("Sent")]))
pageButton = Button("Page", Action([@Set($runs, 2), @ToAssistant("Page")]))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let ticket = form(session.snapshot().forms(), "ticket").clone();
    assert_eq!(session.snapshot().field_issues().len(), 2);

    let page = session.dispatch(Command::TriggerAction {
        component: button_path_by_label(&session, "Page"),
    });
    assert_eq!(page.revision, 1);
    assert!(page.diagnostics.is_empty(), "{:?}", page.diagnostics);
    assert_eq!(page.events.len(), 1);
    assert_eq!(page.events[0].form_name(), None);
    assert_eq!(session.snapshot().state().get("$runs"), Some(&number(2.0)));

    let send = button_path_by_label(&session, "Send");
    let blocked = session.dispatch(Command::TriggerAction {
        component: send.clone(),
    });
    assert_eq!(blocked.mode, RuntimeMode::Ready);
    assert_eq!(blocked.revision, 1, "invalid action is a diagnostic no-op");
    assert!(blocked.effects.is_empty());
    assert!(blocked.events.is_empty());
    assert_eq!(blocked.diagnostics.len(), 1, "{:?}", blocked.diagnostics);
    let diagnostic = &blocked.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Runtime);
    assert_eq!(diagnostic.code(), "validation-failed");
    assert_eq!(diagnostic.path(), Some(ticket.instance_path().as_str()));
    assert!(
        diagnostic
            .hint()
            .is_some_and(|hint| hint.contains("email") && !hint.contains("pageEmail")),
        "{:?}",
        diagnostic.hint()
    );
    assert_eq!(session.snapshot().state().get("$runs"), Some(&number(2.0)));
    assert_eq!(session.snapshot().field_issues().len(), 2);

    let email_path = field_path_in(&ticket, "email");
    let changed = session.dispatch(Command::FieldChange {
        target: email_path,
        value: string("a@b.co"),
    });
    assert_eq!(changed.revision, 2);
    let issues = session.snapshot().field_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].field(), "pageEmail");

    let sent = session.dispatch(Command::TriggerAction { component: send });
    assert_eq!(sent.revision, 3);
    assert!(sent.diagnostics.is_empty(), "{:?}", sent.diagnostics);
    assert_eq!(sent.events.len(), 1);
    assert_eq!(sent.events[0].form_name(), Some("ticket"));
    assert_eq!(session.snapshot().state().get("$runs"), Some(&number(1.0)));
}

#[test]
fn unknown_and_malformed_form_submits_are_diagnostic_noops() {
    let runtime = reference_runtime();
    let source = "root = Stack([ticket, other])\nticket = Form(\"ticket\", [email])\nemail = Input(\"email\", \"Email\")\nother = Text(\"x\")\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let before = session.snapshot().clone();

    for form_path in [
        target("missing.form"),
        target("root"),
        target("root.children[1]"),
    ] {
        let outcome = session.dispatch(Command::SubmitForm {
            form: form_path.clone(),
            patch: object(vec![("email", string("x"))]),
        });
        assert_eq!(outcome.mode, RuntimeMode::Ready);
        assert_eq!(outcome.revision, 0, "{form_path}");
        assert!(outcome.effects.is_empty(), "{form_path}");
        assert!(outcome.events.is_empty(), "{form_path}");
        assert_eq!(outcome.diagnostics.len(), 1, "{form_path}");
        assert_eq!(
            outcome.diagnostics[0].source(),
            crabui::DiagnosticSource::Runtime
        );
        assert_eq!(outcome.diagnostics[0].code(), "runtime-error");
        assert_eq!(outcome.diagnostics[0].path(), Some(form_path.as_str()));
        assert_eq!(session.snapshot(), &before);
    }
}

fn number(value: f64) -> Value {
    Value::Number(crabui::Number::new(value).expect("finite"))
}

#[test]
fn nested_forms_gate_and_submit_their_nearest_fields_only() {
    let runtime = reference_runtime();
    let source = r#"$outer = ""
$inner = ""
$runs = 0
root = Stack([outerForm])
outerForm = Form("outer", [outerField, innerForm, outerSend])
outerField = Input("outer", "Outer", $outer, {required: true})
innerForm = Form("inner", [innerField, innerSend])
innerField = Input("inner", "Inner", $inner, {required: true})
outerSend = Button("Outer Send", Action([@Set($runs, 1), @ToAssistant("Outer")]))
innerSend = Button("Inner Send", Action([@Set($runs, 2), @ToAssistant("Inner")]))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let outer = form(session.snapshot().forms(), "outer").clone();
    let inner = form(session.snapshot().forms(), "inner").clone();
    let outer_send = button_path_by_label(&session, "Outer Send");
    let inner_send = button_path_by_label(&session, "Inner Send");

    let blocked_outer = session.dispatch(Command::TriggerAction {
        component: outer_send.clone(),
    });
    assert_eq!(blocked_outer.revision, 0);
    assert!(blocked_outer.events.is_empty());
    assert_eq!(blocked_outer.diagnostics.len(), 1);
    assert_eq!(blocked_outer.diagnostics[0].code(), "validation-failed");
    assert_eq!(
        blocked_outer.diagnostics[0].path(),
        Some(outer.instance_path().as_str())
    );
    assert!(
        blocked_outer.diagnostics[0]
            .hint()
            .is_some_and(|hint| hint.contains("outer") && !hint.contains("inner"))
    );

    let outer_patched = session.dispatch(Command::SubmitForm {
        form: outer.instance_path().clone(),
        patch: object(vec![("outer", string("ok"))]),
    });
    assert_eq!(outer_patched.revision, 1);
    assert!(
        outer_patched.diagnostics.is_empty(),
        "{:?}",
        outer_patched.diagnostics
    );
    assert!(outer_patched.events.is_empty());
    let issues = session.snapshot().field_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].field(), "inner");

    let outer_ran = session.dispatch(Command::TriggerAction {
        component: outer_send,
    });
    assert_eq!(outer_ran.revision, 2);
    assert!(
        outer_ran.diagnostics.is_empty(),
        "{:?}",
        outer_ran.diagnostics
    );
    assert_eq!(outer_ran.events.len(), 1);
    assert_eq!(outer_ran.events[0].form_name(), Some("outer"));
    assert_eq!(
        outer_ran.events[0].form_state().keys().collect::<Vec<_>>(),
        ["outer"]
    );

    let blocked_inner = session.dispatch(Command::TriggerAction {
        component: inner_send.clone(),
    });
    assert_eq!(blocked_inner.revision, 2);
    assert!(blocked_inner.events.is_empty());
    assert_eq!(blocked_inner.diagnostics.len(), 1);
    assert_eq!(blocked_inner.diagnostics[0].code(), "validation-failed");
    assert_eq!(
        blocked_inner.diagnostics[0].path(),
        Some(inner.instance_path().as_str())
    );
    assert!(
        blocked_inner.diagnostics[0]
            .hint()
            .is_some_and(|hint| hint.contains("inner") && !hint.contains("outer"))
    );

    let inner_patched = session.dispatch(Command::SubmitForm {
        form: inner.instance_path().clone(),
        patch: object(vec![("inner", string("ready"))]),
    });
    assert_eq!(inner_patched.revision, 3);
    assert!(
        inner_patched.diagnostics.is_empty(),
        "{:?}",
        inner_patched.diagnostics
    );
    assert!(session.snapshot().field_issues().is_empty());

    let inner_ran = session.dispatch(Command::TriggerAction {
        component: inner_send,
    });
    assert_eq!(inner_ran.revision, 4);
    assert!(
        inner_ran.diagnostics.is_empty(),
        "{:?}",
        inner_ran.diagnostics
    );
    assert_eq!(inner_ran.events.len(), 1);
    assert_eq!(inner_ran.events[0].form_name(), Some("inner"));
    assert_eq!(
        inner_ran.events[0].form_state().keys().collect::<Vec<_>>(),
        ["inner"]
    );
    assert_eq!(session.snapshot().state().get("$runs"), Some(&number(2.0)));
}

fn library_with_form_action() -> ValidatedLibrary {
    let text = load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    value["schema"]["$defs"]["Form"]["properties"]["action"] =
        serde_json::json!({ "$ref": "#/$defs/ActionExpression" });
    value["components"]["Form"]["signature"] =
        serde_json::json!("Form(name: string, children: any[], action?: ActionExpression)");
    LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

fn form_action_runtime(profile: RuntimeProfile) -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = profile;
    Runtime::new(library_with_form_action(), config).expect("valid runtime")
}
