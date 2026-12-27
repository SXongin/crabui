//! Named tests pinning the deliberate runtime deviations tracked in issue #17.
//!
//! Each test links to [issue #17](https://github.com/SXongin/crabui/issues/17)
//! and ADR 0005 so later channel work does not accidentally revert intentional
//! behavior.

#[allow(dead_code)]
mod common;

use common::{load_library_text, load_validated_library};
use crabui::{
    Command, FieldComponentProfile, HostEventKind, InstancePath, LibrarySpec, Limits,
    MutationState, Object, PersistedMessageState, Runtime, RuntimeConfig, RuntimeMode,
    RuntimeProfile, ToolCatalog, ToolError, ToolOutcome, ValidatedLibrary, Value,
};
use serde_json::json;

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn number(value: f64) -> Value {
    Value::Number(crabui::Number::new(value).expect("finite"))
}

fn object(entries: Vec<(&str, Value)>) -> Object {
    let mut object = Object::with_capacity(entries.len());
    for (key, value) in entries {
        object.insert(key, value);
    }
    object
}

fn target(path: &str) -> InstancePath {
    path.parse().expect("valid instance path")
}

fn runtime_with_tools(tools: &[&str]) -> Runtime {
    let mut config = RuntimeConfig::default();
    config.profile = RuntimeProfile::reference();
    config.tools = ToolCatalog::from_iter(tools.iter().copied());
    Runtime::new(load_validated_library(), config).expect("valid runtime")
}

fn tool_calls(outcome: &crabui::RuntimeOutcome) -> Vec<&crabui::ToolRequest> {
    outcome
        .effects
        .iter()
        .filter_map(|effect| match effect {
            crabui::HostEffect::ToolCall(request) => Some(request),
            crabui::HostEffect::Refresh(_) => None,
        })
        .collect()
}

fn refresh_schedules(outcome: &crabui::RuntimeOutcome) -> Vec<&crabui::RefreshSchedule> {
    outcome
        .effects
        .iter()
        .filter_map(|effect| match effect {
            crabui::HostEffect::Refresh(schedule) => Some(schedule),
            crabui::HostEffect::ToolCall(_) => None,
        })
        .collect()
}

fn library_with_form_action() -> ValidatedLibrary {
    let text = load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    value["schema"]["$defs"]["Form"]["properties"]["action"] =
        json!({ "$ref": "#/$defs/ActionExpression" });
    value["components"]["Form"]["signature"] =
        json!("Form(name: string, children: any[], action?: ActionExpression)");
    LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

fn form_action_runtime() -> Runtime {
    let profile = RuntimeProfile::new()
        .with_form_component_action("Form", "name", "action")
        .with_field(
            FieldComponentProfile::new("Input", "name", "value", "input").with_rules_prop("rules"),
        )
        .with_trigger_action("Button", "action");
    let mut config = RuntimeConfig::default();
    config.profile = profile;
    Runtime::new(library_with_form_action(), config).expect("valid runtime")
}

/// Deviation (issue #17): a surviving Query with unchanged
/// name/tool/args/refresh keeps its result across source merges and does not
/// refetch.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_unchanged_query_does_not_refetch_on_merge_issue_17() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "$status = \"open\"\nroot = Stack([Text(\"a\"), Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let first = tool_calls(&open)[0].request_id();
    let resolved = session.dispatch(Command::ResolveTool {
        request_id: first,
        outcome: ToolOutcome::Success(Value::Object(object(vec![(
            "rows",
            Value::Array(vec![Value::Object(object(vec![("title", string("One"))]))]),
        )]))),
    });
    assert_eq!(resolved.revision, 1);

    let edited = session
        .apply_edit("root = Stack([Text(\"unrelated change\"), Text(tickets.rows[0].title)])\n");
    assert!(edited.effects.is_empty(), "{:?}", edited.effects);
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .generation(),
        1
    );
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .latest_data(),
        Some(&Value::Object(object(vec![(
            "rows",
            Value::Array(vec![Value::Object(object(vec![("title", string("One"),)]))]),
        )]))),
    );

    let replaced = session.replace_source(
        "$status = \"open\"\nroot = Stack([Text(\"replacement\"), Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\n",
    );
    assert!(replaced.effects.is_empty(), "{:?}", replaced.effects);
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .generation(),
        1
    );
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .latest_data(),
        Some(&Value::Object(object(vec![(
            "rows",
            Value::Array(vec![Value::Object(object(vec![("title", string("One"),)]))]),
        )]))),
    );
}

/// Deviation (issue #17): there is no cross-argument Query cache; each
/// statement keeps only its own latest result and refetches whenever its
/// literal dependency changes back to an earlier value.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_no_cross_argument_query_cache_issue_17() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "$status = \"open\"\nroot = Stack([statusField, Text(tickets.rows[0].title), Text(mirror.rows[0].title)])\nstatusField = Input(\"status\", \"Status\", $status)\ntickets = Query(\"listTickets\", {status: $status}, {rows: [{title: \"default\"}]})\nmirror = Query(\"listTickets\", {status: $status}, {rows: [{title: \"mirror\"}]})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let initial = tool_calls(&open);
    assert_eq!(
        initial.len(),
        2,
        "two Query statements with identical tool args fetch independently"
    );
    assert_eq!(initial[0].arguments().get("status"), Some(&string("open")));
    assert_eq!(initial[1].arguments().get("status"), Some(&string("open")));
    assert_ne!(initial[0].request_id(), initial[1].request_id());
    let first_request = initial[0].request_id();

    let resolved = session.dispatch(Command::ResolveTool {
        request_id: initial[0].request_id(),
        outcome: ToolOutcome::Success(Value::Object(object(vec![(
            "rows",
            Value::Array(vec![Value::Object(object(vec![("title", string("Open"))]))]),
        )]))),
    });
    assert_eq!(resolved.revision, 1);

    let closed = session.dispatch(Command::FieldChange {
        target: target("root.children[0]"),
        value: string("closed"),
    });
    let closed_calls = tool_calls(&closed);
    assert_eq!(closed_calls.len(), 2);
    assert!(
        closed_calls
            .iter()
            .all(|request| request.arguments().get("status") == Some(&string("closed")))
    );
    let closed_request = closed_calls[0].request_id();
    session.dispatch(Command::ResolveTool {
        request_id: closed_request,
        outcome: ToolOutcome::Success(Value::Object(object(vec![(
            "rows",
            Value::Array(vec![Value::Object(object(vec![(
                "title",
                string("Closed"),
            )]))]),
        )]))),
    });

    let back_open = session.dispatch(Command::FieldChange {
        target: target("root.children[0]"),
        value: string("open"),
    });
    let reopened_calls = tool_calls(&back_open);
    assert_eq!(
        reopened_calls.len(),
        2,
        "returning to an earlier argument value must refetch, not reuse a cache"
    );
    assert!(
        reopened_calls
            .iter()
            .all(|request| request.arguments().get("status") == Some(&string("open")))
    );
    assert_ne!(reopened_calls[0].request_id(), first_request);
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .generation(),
        3
    );
}

/// Deviation (issue #17): core emits RefreshSchedule descriptors and owns no
/// timers; only the host's refresh command triggers the next fetch.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_host_owned_refresh_timers_issue_17() {
    let runtime = runtime_with_tools(&["listTickets"]);
    let source = "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {page: 1}, {rows: [{title: \"default\"}]}, 5)\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    let schedules = refresh_schedules(&open);
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0].query(), "tickets");
    assert_eq!(schedules[0].generation(), 1);
    assert_eq!(schedules[0].interval_seconds(), 5.0);
    let request = tool_calls(&open)[0].request_id();

    let resolved = session.dispatch(Command::ResolveTool {
        request_id: request,
        outcome: ToolOutcome::Success(Value::Object(object(vec![(
            "rows",
            Value::Array(vec![Value::Object(object(vec![("title", string("One"))]))]),
        )]))),
    });
    assert!(
        resolved.effects.is_empty(),
        "core must not schedule or trigger a timer on its own: {:?}",
        resolved.effects
    );
    assert_eq!(resolved.revision, 1);

    let refreshed = session.dispatch(Command::Refresh {
        query: "tickets".to_owned(),
    });
    let calls = tool_calls(&refreshed);
    assert_eq!(calls.len(), 1);
    let schedules = refresh_schedules(&refreshed);
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0].generation(), 2);
    assert_eq!(schedules[0].interval_seconds(), 5.0);

    let unknown = session.dispatch(Command::Refresh {
        query: "missing".to_owned(),
    });
    assert_eq!(unknown.revision, refreshed.revision);
    assert!(unknown.effects.is_empty());
    assert_eq!(unknown.diagnostics.len(), 1);
    assert_eq!(unknown.diagnostics[0].code(), "runtime-error");

    let zero = "root = Stack([Text(q.rows[0].title)])\nq = Query(\"listTickets\", {}, {rows: [{title: \"0\"}]}, 0)\n";
    let (closed_session, closed_open) = runtime.ready(zero, PersistedMessageState::default());
    assert!(refresh_schedules(&closed_open).is_empty());
    assert_eq!(closed_session.snapshot().query_statuses().len(), 1);
}

/// Deviation (issue #17): the tool catalog is synchronous and case-sensitive;
/// a missing or differently cased tool fails immediately with `tool-not-found`
/// and its hint lists catalog names in insertion order without emitting a
/// tool-call effect.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_synchronous_case_sensitive_tool_catalog_issue_17() {
    let runtime = runtime_with_tools(&["Search", "listTickets", "summarize"]);
    let wrong_case = "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listtickets\", {status: \"open\"}, {rows: [{title: \"default\"}]})\n";
    let (session, open) = runtime.ready(wrong_case, PersistedMessageState::default());
    assert!(tool_calls(&open).is_empty());
    assert!(open.effects.is_empty());
    let diagnostic = &open.diagnostics[0];
    assert_eq!(diagnostic.source(), crabui::DiagnosticSource::Query);
    assert_eq!(diagnostic.code(), "tool-not-found");
    assert_eq!(diagnostic.statement_id(), Some("tickets"));
    assert_eq!(diagnostic.tool_name(), Some("listtickets"));
    let hint = diagnostic.hint().expect("catalog hint");
    let search = hint.find("Search").expect("Search in hint");
    let list = hint.find("listTickets").expect("listTickets in hint");
    let summarize = hint.find("summarize").expect("summarize in hint");
    assert!(search < list && list < summarize, "{hint}");
    assert_eq!(
        session
            .snapshot()
            .query_status("tickets")
            .expect("status")
            .errors()
            .len(),
        1
    );

    let exact = "root = Stack([Text(tickets.rows[0].title)])\ntickets = Query(\"listTickets\", {status: \"open\"}, {rows: [{title: \"default\"}]})\n";
    let (_, exact_open) = runtime.ready(exact, PersistedMessageState::default());
    assert!(
        exact_open.diagnostics.is_empty(),
        "{:?}",
        exact_open.diagnostics
    );
    assert_eq!(tool_calls(&exact_open).len(), 1);
    assert_eq!(tool_calls(&exact_open)[0].tool(), "listTickets");

    let catalog = ToolCatalog::from_iter(["Search", "search"]);
    assert!(catalog.contains("Search"));
    assert!(catalog.contains("search"));
    assert!(!catalog.contains("SEARCH"));
}

/// Deviation (issue #17): while a mutation-suspended action plan is awaiting
/// tool resolution, user interactions and source replacement/edits are
/// diagnostic no-ops; only `ResolveTool` (and reads) proceed.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_interaction_and_source_rejection_while_mutation_suspended_issue_17() {
    let runtime = runtime_with_tools(&["createTicket"]);
    let source = r#"$note = "before"
root = Stack([contact, pageField, otherButton, statusText])
contact = Form("contact", [noteField, send])
noteField = Input("note", "Note", $note)
send = Button("Send", Action([@Run(newTicket), @ToAssistant("after")]))
pageField = Input("other", "Other")
otherButton = Button("Other", Action([@ToAssistant("other run")]))
statusText = Text(newTicket.status)
newTicket = Mutation("createTicket", {title: $note})
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);

    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0].children[1]"),
    });
    assert_eq!(triggered.revision, 1);
    let request_id = tool_calls(&triggered)[0].request_id();
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("status")
            .status(),
        MutationState::Loading
    );
    let before = session.snapshot().clone();

    let rejected = [
        Command::FieldChange {
            target: target("root.children[1]"),
            value: string("changed"),
        },
        Command::TriggerAction {
            component: target("root.children[0].children[1]"),
        },
        Command::TriggerAction {
            component: target("root.children[2]"),
        },
        Command::SubmitForm {
            form: target("root.children[0]"),
            patch: object(vec![("note", string("submitted"))]),
        },
    ];
    for command in rejected {
        let label = format!("{command:?}");
        let outcome = session.dispatch(command);
        assert_eq!(outcome.revision, 1, "{label}");
        assert!(outcome.effects.is_empty(), "{label}");
        assert!(outcome.events.is_empty(), "{label}");
        assert_eq!(outcome.diagnostics.len(), 1, "{label}");
        assert_eq!(outcome.diagnostics[0].code(), "runtime-error", "{label}");
        assert_eq!(session.snapshot(), &before, "{label}");
    }

    let source_before = session.source().to_owned();
    for outcome in [
        session.replace_source("root = Stack([Text(\"replaced\")])\n"),
        session.apply_edit("root = Stack([Text(\"edited\")])\n"),
    ] {
        assert_eq!(outcome.revision, 1);
        assert!(outcome.effects.is_empty());
        assert!(outcome.events.is_empty());
        assert_eq!(outcome.diagnostics.len(), 1);
        assert_eq!(outcome.diagnostics[0].code(), "runtime-error");
        assert_eq!(session.snapshot(), &before);
        assert_eq!(session.source(), source_before);
    }

    let resolved = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert_eq!(resolved.revision, 2);
    assert_eq!(resolved.events.len(), 1);
    assert_eq!(
        resolved.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "after".to_owned(),
            context: None,
        }
    );
}

/// Deviation (issue #17): every form-scoped action is validation-gated after
/// pending writes are stored; an invalid form runs zero steps and emits no
/// events/effects while exposing `validation-failed`.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_validation_gated_form_actions_issue_17() {
    let runtime = runtime_with_tools(&[]);
    let source = r#"$email = ""
$runs = 0
root = Stack([ticket])
ticket = Form("contact", [emailField, send])
emailField = Input("email", "Email", $email, {required: true, email: true})
send = Button("Send", Action([@Set($runs, 1), @ToAssistant("Sent")]))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let ticket = session
        .snapshot()
        .forms()
        .iter()
        .find(|form| form.name() == "contact")
        .expect("contact form")
        .clone();
    assert_eq!(session.snapshot().field_issues().len(), 1);
    let send_path = target("root.children[0].children[1]");
    let blocked = session.dispatch(Command::TriggerAction {
        component: send_path.clone(),
    });
    assert_eq!(blocked.revision, 0);
    assert!(blocked.effects.is_empty());
    assert!(blocked.events.is_empty());
    assert_eq!(blocked.diagnostics.len(), 1);
    assert_eq!(blocked.diagnostics[0].code(), "validation-failed");
    assert_eq!(
        blocked.diagnostics[0].path(),
        Some(ticket.instance_path().as_str())
    );
    assert_eq!(session.snapshot().state().get("$runs"), Some(&number(0.0)));

    let email_path = ticket
        .fields()
        .iter()
        .find(|field| field.name() == "email")
        .expect("email field")
        .instance_path()
        .clone();
    let fixed = session.dispatch(Command::FieldChange {
        target: email_path,
        value: string("a@b.co"),
    });
    assert_eq!(fixed.revision, 1);
    assert!(session.snapshot().field_issues().is_empty());
    let sent = session.dispatch(Command::TriggerAction {
        component: send_path,
    });
    assert_eq!(sent.revision, 2);
    assert!(sent.diagnostics.is_empty(), "{:?}", sent.diagnostics);
    assert_eq!(sent.events.len(), 1);
    assert_eq!(sent.events[0].form_name(), Some("contact"));
    assert_eq!(session.snapshot().state().get("$runs"), Some(&number(1.0)));
}

/// Deviation (issue #17): `SubmitForm` takes a field-name patch, ignores
/// unknown keys, stores bound state, validates the form, and runs the form's
/// descriptor action only when all fields pass.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_field_name_submit_form_patches_issue_17() {
    let runtime = form_action_runtime();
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
    let signup = session
        .snapshot()
        .forms()
        .iter()
        .find(|form| form.name() == "signup")
        .expect("signup form")
        .clone();
    assert!(signup.has_action());
    assert_eq!(signup.action_prop(), Some("action"));
    let form_path = signup.instance_path().clone();

    let invalid = session.dispatch(Command::SubmitForm {
        form: form_path.clone(),
        patch: object(vec![
            ("email", string("bad")),
            ("tier", string("gold")),
            ("$email", string("ignored-state-key")),
            ("unknown", string("ignored")),
        ]),
    });
    assert_eq!(invalid.revision, 1);
    assert!(invalid.effects.is_empty());
    assert!(invalid.events.is_empty());
    assert_eq!(invalid.diagnostics.len(), 1);
    assert_eq!(invalid.diagnostics[0].code(), "validation-failed");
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
    assert!(session.snapshot().state().get("$unknown").is_none());

    let valid = session.dispatch(Command::SubmitForm {
        form: form_path,
        patch: object(vec![("email", string("a@b.co"))]),
    });
    assert_eq!(valid.revision, 2);
    assert!(valid.diagnostics.is_empty(), "{:?}", valid.diagnostics);
    assert_eq!(valid.events.len(), 1);
    assert_eq!(
        valid.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "Submitted".to_owned(),
            context: None,
        }
    );
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("a@b.co"))
    );
    assert_eq!(
        session.snapshot().state().get("$tier"),
        Some(&string("gold"))
    );
    assert_eq!(
        session.snapshot().state().get("$submitted"),
        Some(&Value::Bool(true))
    );
}

/// Deviation (issue #17): form and field roles come from a runtime profile;
/// core contains no hardcoded component names, so the neutral default treats
/// Form/Input/Button as plain components while a custom profile supplies
/// form/field semantics and componentType strings.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_profile_driven_forms_issue_17() {
    let library = load_validated_library();
    let source = "$note = \"old\"\nroot = Stack([field, send])\nfield = Input(\"note\", \"Note\", $note)\nsend = Button(\"Send\", @ToAssistant(\"Sent\"))\n";

    let neutral = Runtime::new(library.clone(), RuntimeConfig::default()).expect("runtime");
    let (mut neutral_session, _) = neutral.ready(source, PersistedMessageState::default());
    assert!(neutral_session.snapshot().forms().is_empty());
    assert!(neutral_session.snapshot().field_values().is_empty());
    let before = neutral_session.snapshot().clone();
    let field_rejected = neutral_session.dispatch(Command::FieldChange {
        target: target("root.children[0]"),
        value: string("rush"),
    });
    assert_eq!(field_rejected.revision, 0);
    assert_eq!(field_rejected.diagnostics.len(), 1);
    assert_eq!(field_rejected.diagnostics[0].code(), "runtime-error");
    let action_rejected = neutral_session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(action_rejected.revision, 0);
    assert!(action_rejected.events.is_empty());
    assert_eq!(neutral_session.snapshot(), &before);

    let profile = RuntimeProfile::new()
        .with_form_component("Form", "name")
        .with_field_component("Input", "name", "value", "text-box")
        .with_trigger_action("Button", "action");
    let mut config = RuntimeConfig::default();
    config.profile = profile;
    let runtime = Runtime::new(library, config).expect("runtime");
    let (mut session, _) = runtime.ready(source, PersistedMessageState::default());
    let changed = session.dispatch(Command::FieldChange {
        target: target("root.children[0]"),
        value: string("rush"),
    });
    assert_eq!(changed.revision, 1);
    assert!(changed.diagnostics.is_empty(), "{:?}", changed.diagnostics);
    let sent = session.dispatch(Command::TriggerAction {
        component: target("root.children[1]"),
    });
    assert_eq!(sent.revision, 2);
    assert_eq!(sent.events.len(), 1);
    let event = &sent.events[0];
    assert_eq!(event.form_name(), None);
    assert_eq!(event.form_state().get("$note"), Some(&string("rush")));
    let field_entry = match event.form_state().get("note") {
        Some(Value::Object(entry)) => entry,
        other => panic!("expected field entry, got {other:?}"),
    };
    assert_eq!(field_entry.get("value"), Some(&string("rush")));
    assert_eq!(field_entry.get("componentType"), Some(&string("text-box")));
}

/// Deviation (issue #17): fields are stored per (form instance path, field
/// name) with stable instance paths, so inline and `@Each` form instances are
/// independently editable and persisted.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_instance_path_field_storage_issue_17() {
    let runtime = runtime_with_tools(&[]);
    let source = r#"$first = ""
$second = ""
$items = ["a", "b"]
root = Stack([formA, formB, list])
formA = Form("alpha", [inputA])
inputA = Input("email", "A", $first)
formB = Form("beta", [inputB])
inputB = Input("email", "B", $second)
list = Stack(@Each($items, "item", Form(item, [Input("note", "Note", item)])))
"#;
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    let forms = session.snapshot().forms().to_vec();
    assert_eq!(forms.len(), 4, "{forms:?}");
    let form = |name: &str| {
        session
            .snapshot()
            .forms()
            .iter()
            .find(|form| form.name() == name)
            .unwrap_or_else(|| panic!("missing form {name:?}"))
            .clone()
    };
    let alpha = form("alpha");
    let beta = form("beta");
    let each_a = form("a");
    let each_b = form("b");
    assert_ne!(alpha.instance_path(), beta.instance_path());
    assert_ne!(each_a.instance_path(), each_b.instance_path());
    assert_ne!(
        each_a.fields()[0].instance_path(),
        each_b.fields()[0].instance_path()
    );

    let alpha_email = alpha.fields()[0].instance_path().clone();
    let beta_email = beta.fields()[0].instance_path().clone();
    let each_a_note = each_a.fields()[0].instance_path().clone();
    let each_b_note = each_b.fields()[0].instance_path().clone();
    let changed_alpha = session.dispatch(Command::FieldChange {
        target: alpha_email.clone(),
        value: string("a@x.co"),
    });
    assert_eq!(changed_alpha.revision, 1);
    let changed_a = session.dispatch(Command::FieldChange {
        target: each_a_note.clone(),
        value: string("only a"),
    });
    assert_eq!(changed_a.revision, 2);
    let snapshot = session.snapshot();
    let value_at = |path: &InstancePath| {
        snapshot
            .field_values()
            .iter()
            .find(|field| field.instance_path() == path)
            .map(|field| field.value().clone())
    };
    assert_eq!(value_at(&alpha_email), Some(string("a@x.co")));
    assert_eq!(value_at(&beta_email), Some(string("")));
    assert_eq!(value_at(&each_a_note), Some(string("only a")));
    assert_eq!(value_at(&each_b_note), Some(string("b")));
    assert_eq!(
        session.snapshot().state().get("$first"),
        Some(&string("a@x.co"))
    );
    assert_eq!(session.snapshot().state().get("$second"), Some(&string("")));

    let persisted = session.persisted_state();
    let json = serde_json::to_string(&persisted).expect("serialize persisted state");
    let restored: PersistedMessageState =
        serde_json::from_str(&json).expect("deserialize persisted state");
    let (reopened, _) = runtime.ready(source, restored);
    let reopened_snapshot = reopened.snapshot();
    let reopened_value = |path: &InstancePath| {
        reopened_snapshot
            .field_values()
            .iter()
            .find(|field| field.instance_path() == path)
            .map(|field| field.value().clone())
    };
    assert_eq!(reopened_value(&alpha_email), Some(string("a@x.co")));
    assert_eq!(reopened_value(&each_a_note), Some(string("only a")));
    assert_eq!(reopened_value(&each_b_note), Some(string("b")));
}

/// Deviation (issue #17): state defaults evaluate in source order; only absent
/// or pristine keys take new defaults; persisted state loads non-pristine;
/// every explicit write including `@Reset` clears pristine even for equal
/// values; keys are never deleted.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_state_default_pristine_policy_issue_17() {
    let runtime = runtime_with_tools(&[]);
    let source = "$a = $b + 1\n$b = 2\n$label = $missing == null ? \"absent\" : \"present\"\nroot = Stack([reset, field])\nreset = Button(\"Reset\", @Reset($b))\nfield = Input(\"b\", \"B\", $b)\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.diagnostics.is_empty(), "{:?}", open.diagnostics);
    assert_eq!(
        session.snapshot().state().keys().collect::<Vec<_>>(),
        ["$a", "$b", "$label", "$missing"]
    );
    assert_eq!(session.snapshot().state().get("$a"), Some(&number(1.0)));
    assert_eq!(session.snapshot().state().get("$b"), Some(&number(2.0)));
    assert_eq!(
        session.snapshot().state().get("$label"),
        Some(&string("absent"))
    );
    assert_eq!(
        session.snapshot().state().get("$missing"),
        Some(&Value::Null)
    );

    let changed_defaults = session.replace_source(
        "$a = $b + 1\n$b = 10\n$label = $missing == null ? \"absent\" : \"present\"\nroot = Stack([reset, field])\nreset = Button(\"Reset\", @Reset($b))\nfield = Input(\"b\", \"B\", $b)\n",
    );
    assert_eq!(changed_defaults.revision, 1);
    assert_eq!(
        session.snapshot().state().get("$a"),
        Some(&number(1.0)),
        "source-order defaults recompute for pristine keys"
    );
    assert_eq!(session.snapshot().state().get("$b"), Some(&number(10.0)));

    let persisted = session.persisted_state();
    let restored: PersistedMessageState =
        serde_json::from_str(&serde_json::to_string(&persisted).expect("serialize"))
            .expect("deserialize");
    let reopened = runtime.ready(
        "$a = 0\n$b = 0\n$label = \"other\"\nroot = Stack([reset, field])\nreset = Button(\"Reset\", @Reset($b))\nfield = Input(\"b\", \"B\", $b)\n",
        restored,
    );
    assert_eq!(
        reopened.0.snapshot().state().get("$a"),
        Some(&number(1.0)),
        "persisted values load non-pristine and are not overwritten by defaults"
    );
    assert_eq!(reopened.0.snapshot().state().get("$b"), Some(&number(10.0)));
    assert_eq!(
        reopened.0.snapshot().state().get("$label"),
        Some(&string("absent"))
    );

    let same_as_default = session.dispatch(Command::FieldChange {
        target: target("root.children[1]"),
        value: number(10.0),
    });
    assert_eq!(same_as_default.revision, 2);
    let next_default = session.replace_source(
        "$a = $b + 1\n$b = 55\n$label = $missing == null ? \"absent\" : \"present\"\nroot = Stack([reset, field])\nreset = Button(\"Reset\", @Reset($b))\nfield = Input(\"b\", \"B\", $b)\n",
    );
    assert_eq!(next_default.revision, 3);
    assert_eq!(
        session.snapshot().state().get("$b"),
        Some(&number(10.0)),
        "an explicit write clears pristine even when equal to the default"
    );

    let reset = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(reset.revision, 4);
    assert_eq!(session.snapshot().state().get("$b"), Some(&number(55.0)));
    let after_reset_default = session.replace_source(
        "$a = $b + 1\n$b = 77\n$label = $missing == null ? \"absent\" : \"present\"\nroot = Stack([reset, field])\nreset = Button(\"Reset\", @Reset($b))\nfield = Input(\"b\", \"B\", $b)\n",
    );
    assert_eq!(after_reset_default.revision, 5);
    assert_eq!(
        session.snapshot().state().get("$b"),
        Some(&number(55.0)),
        "explicit @Reset clears pristine"
    );

    let deleted_declaration = session.apply_edit("$b = null\n");
    assert_eq!(deleted_declaration.revision, 6);
    assert_eq!(
        session.snapshot().state().get("$b"),
        Some(&number(55.0)),
        "removing a declaration never deletes its state key"
    );
}

/// Deviation (issue #17): core owns no timeouts; host cancellation or timeout
/// is delivered as a structured `ToolOutcome::Error` and nothing in core
/// autocompletes or times out a loading mutation.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`)
#[test]
fn deviation_no_timeouts_or_timers_in_core_issue_17() {
    let runtime = runtime_with_tools(&["save"]);
    let source = "$title = \"Bug\"\nroot = Stack([send])\nsend = Button(\"Send\", Action([@Run(save), @ToAssistant(\"saved\")]))\nsave = Mutation(\"save\", {title: $title})\n";
    let (mut session, open) = runtime.ready(source, PersistedMessageState::default());
    assert!(open.effects.is_empty());
    let triggered = session.dispatch(Command::TriggerAction {
        component: target("root.children[0]"),
    });
    assert_eq!(triggered.revision, 1);
    let request_id = tool_calls(&triggered)[0].request_id();
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("status")
            .status(),
        MutationState::Loading
    );

    let before = session.snapshot().clone();
    for _ in 0..100 {
        assert_eq!(session.snapshot(), &before);
        assert!(session.snapshot().diagnostics().is_empty());
        assert_eq!(session.snapshot().revision(), 1);
        assert_eq!(session.snapshot().mode(), RuntimeMode::Ready);
    }
    assert_eq!(
        session
            .snapshot()
            .mutation_status("save")
            .expect("status")
            .status(),
        MutationState::Loading,
        "core must not time out a loading mutation on its own"
    );

    let cancelled = session.dispatch(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Error(ToolError::new("host timed out")),
    });
    assert_eq!(cancelled.revision, 2);
    assert!(cancelled.events.is_empty());
    assert_eq!(cancelled.diagnostics.len(), 1);
    assert_eq!(cancelled.diagnostics[0].code(), "tool-error");
    assert_eq!(cancelled.diagnostics[0].message(), "host timed out");
    let status = session.snapshot().mutation_status("save").expect("status");
    assert_eq!(status.status(), MutationState::Error);
    assert_eq!(
        status.error().map(|error| (error.code(), error.message())),
        Some(("tool-error", "host timed out"))
    );

    let scheduled_runtime = runtime_with_tools(&["listTickets"]);
    let source = "root = Stack([Text(q.rows[0].title)])\nq = Query(\"listTickets\", {}, {rows: [{title: \"0\"}]}, 5)\n";
    let (scheduled, open) = scheduled_runtime.ready(source, PersistedMessageState::default());
    assert_eq!(refresh_schedules(&open).len(), 1);
    assert!(refresh_schedules(&open)[0].interval_seconds().is_finite());
    assert_eq!(scheduled.snapshot().mode(), RuntimeMode::Ready);
}

/// Deviation (issue #17): when `max_nesting_depth` is disabled (`0`) or set
/// above the inherent stack-safety ceiling, parsing and evaluation still
/// enforce fixed ceilings (128 parser nesting, 256 evaluator frames) and drop
/// only the offending statement with non-fatal `limit-exceeded`.
///
/// [issue #17](https://github.com/SXongin/crabui/issues/17) ·
/// ADR 0005 (`docs/adr/0005-runtime-evaluator-forms-actions-effects.md`) ·
/// ADR 0007 amendment
#[test]
fn deviation_evaluation_limit_stack_ceiling_issue_17() {
    let library = load_validated_library();
    let mut config = RuntimeConfig::default();
    config.limits = Limits::default().with_max_nesting_depth(0);
    let runtime = Runtime::new(library, config).expect("valid runtime");

    let depth = 150usize;
    let nested = format!(
        "root = Text(\"ok\")\ndeep = {}1{}\n",
        "[".repeat(depth),
        "]".repeat(depth)
    );
    let (mut session, open) = runtime.ready(&nested, PersistedMessageState::default());
    let diagnostic = open
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "limit-exceeded")
        .expect("stack-safety ceiling diagnostic");
    assert_eq!(diagnostic.statement_id(), Some("deep"));
    assert!(
        diagnostic.message().contains("stack-safety ceiling of 128"),
        "{}",
        diagnostic.message()
    );
    assert!(!diagnostic.message().contains("limit of 0"));
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "parse-exception")
    );
    assert!(session.snapshot().evaluated_tree().root().is_some());

    let mut source = String::from("root = Stack([a1099])\n");
    for index in 0..=1099 {
        if index == 0 {
            source.push_str("a0 = Text(\"x\")\n");
        } else {
            source.push_str(&format!("a{index} = Stack([a{}])\n", index - 1));
        }
    }
    let (_, open) = runtime.ready(&source, PersistedMessageState::default());
    let diagnostic = open
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "limit-exceeded")
        .expect("evaluator stack-safety ceiling diagnostic");
    assert!(
        diagnostic.message().contains("stack-safety ceiling of 256"),
        "{}",
        diagnostic.message()
    );
    assert!(!diagnostic.message().contains("limit of 0"));
    assert!(
        open.diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "parse-exception")
    );

    let recovered = session.replace_source("root = Stack([Text(\"recovered\")])\n");
    assert_eq!(recovered.revision, 1);
    assert!(
        recovered.diagnostics.is_empty(),
        "{:?}",
        recovered.diagnostics
    );
    assert!(session.snapshot().evaluated_tree().root().is_some());
    assert_eq!(
        session
            .snapshot()
            .evaluated_tree()
            .root()
            .map(|root| match root {
                crabui::Node::Component(component) => component.component(),
                _ => "non-component",
            }),
        Some("Stack")
    );
}
