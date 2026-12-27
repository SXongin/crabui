//! Public-API end-to-end tests for decoded callbacks, mutations, and events.

#[allow(dead_code)]
mod common;

use common::{
    assert_runtime_error, channel_with_tools, number, patch, ready_session, string, tool_requests,
};
use crabui_channel_feishu::{
    Command, DiagnosticSource, HostEventKind, Interaction, MessageRecord, MutationState, ToolError,
    ToolKind, ToolOutcome, Value, decode_card_action,
};
use serde_json::json;

fn object(entries: Vec<(&str, Value)>) -> Value {
    Value::Object(patch(entries))
}

fn form_entry(value: Value, component_type: &str) -> Value {
    Value::Object(patch(vec![
        ("value", value),
        ("componentType", string(component_type)),
    ]))
}

#[test]
fn decoded_button_select_and_numeric_input_callbacks_drive_session() {
    let source = r#"$count = 0
$name = "Ada"
$priority = "core"
root = Root([input, select, actions, status])
input = NumberInput("Count", $count)
select = Select("Priority", $priority, [Option("core", "Core"), Option("web", "Web")])
actions = Actions([inc])
inc = Button("+1", Action([@Set($count, $count + 1)]))
status = Section("Count: " + $count + " · " + $name + " · " + $priority)
"#;
    let (mut session, opened) = ready_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    assert_eq!(opened.forms, session.snapshot().forms());

    let button_payload = json!({
        "schema": "2.0",
        "event": {
            "action": {
                "tag": "button",
                "value": {"actionId": "root.children[2].items[0]"}
            }
        }
    });
    let button = decode_card_action(&button_payload, &opened.forms).expect("button decodes");
    assert_eq!(
        button.action_id.as_deref(),
        Some("root.children[2].items[0]")
    );
    assert_eq!(button.value, None);
    assert_eq!(button.patch, None);
    let triggered = session.apply_interaction(button);
    assert!(
        triggered.diagnostics.is_empty(),
        "{:?}",
        triggered.diagnostics
    );
    assert!(triggered.effects.is_empty());
    assert!(triggered.events.is_empty());
    assert_eq!(triggered.record, session.record());
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
    assert_eq!(
        triggered.card.as_json()["body"]["elements"][3]["content"],
        "Count: 1 · Ada · core"
    );

    let select_payload = json!({
        "action": {
            "option": "web",
            "value": {"actionId": "root.children[1]"}
        }
    });
    let select = decode_card_action(&select_payload, &opened.forms).expect("select decodes");
    assert_eq!(select.value, Some(string("web")));
    let selected = session.apply_interaction(select);
    assert!(
        selected.diagnostics.is_empty(),
        "{:?}",
        selected.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$priority"),
        Some(&string("web"))
    );
    assert_eq!(
        selected.card.as_json()["body"]["elements"][1]["initial_option"],
        "Web"
    );
    assert_eq!(
        selected.card.as_json()["body"]["elements"][3]["content"],
        "Count: 1 · Ada · web"
    );

    let input_payload = json!({
        "action": {
            "input_value": "4,200",
            "value": {"actionId": "root.children[0]", "kind": "number"}
        }
    });
    let input = decode_card_action(&input_payload, &opened.forms).expect("input decodes");
    assert_eq!(input.value, Some(number(4200.0)));
    let changed = session.apply_interaction(input);
    assert!(changed.diagnostics.is_empty(), "{:?}", changed.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$count"),
        Some(&number(4200.0))
    );
    assert_eq!(
        changed.card.as_json()["body"]["elements"][0]["default_value"],
        "4200"
    );
    assert_eq!(
        changed.card.as_json()["body"]["elements"][3]["content"],
        "Count: 4200 · Ada · web"
    );
    assert_eq!(changed.record, session.record());
    assert_eq!(changed.forms, session.snapshot().forms());
}

#[test]
fn decoded_form_submit_filters_coerces_and_runs_descriptor_action() {
    let source = r#"$title = ""
$points = 3
$team = "core"
$saved = "no"
root = Root([frm, status])
frm = Form("New task", "Create", [TextInput("Title", $title), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")])], Action([@Set($saved, "yes"), @ToAssistant("Saved")]))
status = Section("Saved: **" + $saved + "**")
"#;
    let (mut session, opened) = ready_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    assert_eq!(opened.forms.len(), 1);
    let form_path = opened.forms[0].instance_path().as_str().to_owned();
    assert_eq!(form_path, "root.children[0]");
    assert_eq!(opened.forms[0].name(), "New task");
    assert_eq!(opened.forms[0].action_prop(), Some("action"));
    assert!(opened.forms[0].has_action());

    let invalid_number_payload = json!({
        "schema": "2.0",
        "event": {
            "action": {
                "name": form_path,
                "form_value": {
                    "title": "Draft",
                    "points": "not-a-number",
                    "team": "web",
                    "unknown": "dropped",
                    "$title": "also-dropped"
                }
            }
        }
    });
    let invalid_number =
        decode_card_action(&invalid_number_payload, &opened.forms).expect("form decodes");
    assert_eq!(
        invalid_number.action_id.as_deref(),
        Some(form_path.as_str())
    );
    assert_eq!(invalid_number.value, None);
    assert_eq!(
        invalid_number.patch,
        Some(patch(vec![
            ("title", string("Draft")),
            ("team", string("web")),
        ]))
    );
    let first = session.apply_interaction(invalid_number);
    assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
    assert!(first.effects.is_empty());
    assert_eq!(first.record, session.record());
    assert_eq!(
        session.snapshot().state().get("$title"),
        Some(&string("Draft"))
    );
    assert_eq!(
        session.snapshot().state().get("$points"),
        Some(&number(3.0)),
        "invalid numeric callback value keeps the current field value"
    );
    assert_eq!(
        session.snapshot().state().get("$team"),
        Some(&string("web"))
    );
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&string("yes"))
    );
    assert!(session.snapshot().state().get("$unknown").is_none());
    assert_eq!(first.events.len(), 1);
    assert_eq!(
        first.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "Saved".to_owned(),
            context: None,
        }
    );
    assert_eq!(first.events[0].form_name(), Some("New task"));
    let form_state = first.events[0].form_state();
    assert_eq!(
        form_state.keys().collect::<Vec<_>>(),
        ["title", "points", "team"]
    );
    assert_eq!(
        form_state.get("title"),
        Some(&form_entry(string("Draft"), "text"))
    );
    assert_eq!(
        form_state.get("points"),
        Some(&form_entry(number(3.0), "number"))
    );
    assert_eq!(
        form_state.get("team"),
        Some(&form_entry(string("web"), "select"))
    );
    assert_eq!(
        first.card.as_json()["body"]["elements"][1]["content"],
        "Saved: **yes**"
    );
    assert_eq!(
        first.card.as_json()["body"]["elements"][0]["elements"][0]["default_value"],
        "Draft"
    );
    assert_eq!(
        first.card.as_json()["body"]["elements"][0]["elements"][1]["default_value"],
        "3"
    );
    assert_eq!(
        first.card.as_json()["body"]["elements"][0]["elements"][2]["initial_option"],
        "Web"
    );
    assert_eq!(first.forms, session.snapshot().forms());
    assert!(session.snapshot().field_issues().is_empty());

    let valid_payload = json!({
        "action": {
            "value": {"actionId": form_path},
            "form_value": {
                "title": "Final",
                "points": "1,234.5",
                "team": "core"
            }
        }
    });
    let valid = decode_card_action(&valid_payload, &first.forms).expect("form decodes");
    assert_eq!(
        valid.patch,
        Some(patch(vec![
            ("title", string("Final")),
            ("points", number(1234.5)),
            ("team", string("core")),
        ]))
    );
    let second = session.apply_interaction(valid);
    assert!(second.diagnostics.is_empty(), "{:?}", second.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$title"),
        Some(&string("Final"))
    );
    assert_eq!(
        session.snapshot().state().get("$points"),
        Some(&number(1234.5))
    );
    assert_eq!(
        session.snapshot().state().get("$team"),
        Some(&string("core"))
    );
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&string("yes"))
    );
    assert_eq!(second.events.len(), 1);
    assert_eq!(second.events[0].form_name(), Some("New task"));
    assert_eq!(
        second.card.as_json()["body"]["elements"][1]["content"],
        "Saved: **yes**"
    );
    assert_eq!(
        second.card.as_json()["body"]["elements"][0]["elements"][0]["default_value"],
        "Final"
    );
    assert_eq!(
        second.card.as_json()["body"]["elements"][0]["elements"][1]["default_value"],
        "1234.5"
    );
    assert_eq!(
        second.card.as_json()["body"]["elements"][0]["elements"][2]["initial_option"],
        "Core"
    );
    assert_eq!(second.record, session.record());
}

#[test]
fn form_submit_mutation_resolves_success_and_resumes_action_events() {
    let channel = channel_with_tools(&["createTicket"]);
    let source = r#"$note = "before"
$saved = "no"
root = Root([frm, status])
frm = Form("ticket", "Send", [TextInput("Note", $note)], Action([@Run(newTicket), @Set($saved, "yes"), @ToAssistant("Created")]))
status = Section("Saved: " + $saved + " · Status: " + newTicket.status)
newTicket = Mutation("createTicket", {note: $note})
"#;
    let (mut session, opened) = channel.open_ready(&MessageRecord::new(source));
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    assert!(opened.effects.is_empty());
    assert_eq!(opened.forms.len(), 1);
    assert_eq!(opened.forms[0].name(), "ticket");
    assert_eq!(
        opened.card.as_json()["body"]["elements"][1]["content"],
        "Saved: no · Status: idle"
    );

    let started = session.submit_form("root.children[0]", patch(vec![("note", string("Ship it"))]));
    assert!(started.diagnostics.is_empty(), "{:?}", started.diagnostics);
    assert!(started.events.is_empty());
    let requests = tool_requests(&started.effects);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].tool(), "createTicket");
    assert_eq!(requests[0].kind(), ToolKind::Mutation);
    assert_eq!(
        requests[0].arguments().get("note"),
        Some(&string("Ship it"))
    );
    let request_id = requests[0].request_id();
    assert_eq!(
        started.card.as_json()["body"]["elements"][1]["content"],
        "Saved: no · Status: loading"
    );
    assert_eq!(
        started.card.as_json()["body"]["elements"][0]["elements"][0]["default_value"],
        "Ship it"
    );
    assert_eq!(started.record, session.record());
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("Ship it"))
    );
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&string("no"))
    );
    assert_eq!(started.forms, session.snapshot().forms());

    let before_blocked = session.snapshot().clone();
    let before_card = started.card.clone();
    let field_path = started.forms[0].fields()[0]
        .instance_path()
        .as_str()
        .to_owned();
    let blocked = session.apply_interaction(Interaction {
        action_id: Some(field_path),
        value: Some(string("blocked")),
        patch: None,
    });
    assert_eq!(blocked.card, before_card);
    assert_eq!(blocked.record, started.record);
    assert!(blocked.effects.is_empty());
    assert!(blocked.events.is_empty());
    assert_eq!(blocked.diagnostics.len(), 1, "{:?}", blocked.diagnostics);
    assert_runtime_error(&blocked.diagnostics[0]);
    assert_eq!(session.snapshot(), &before_blocked);
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("Ship it"))
    );

    let resolved = session.dispatch_command(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(patch(vec![("id", number(7.0))]))),
    });
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("mutation")
            .status(),
        MutationState::Success
    );
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );
    assert!(resolved.effects.is_empty());
    assert_eq!(resolved.events.len(), 1);
    let event = &resolved.events[0];
    assert_eq!(
        event.kind(),
        &HostEventKind::ContinueConversation {
            message: "Created".to_owned(),
            context: None,
        }
    );
    assert_eq!(event.form_name(), Some("ticket"));
    assert_eq!(event.form_state().keys().collect::<Vec<_>>(), ["note"]);
    assert_eq!(
        event.form_state().get("note"),
        Some(&form_entry(string("Ship it"), "text"))
    );
    assert_eq!(
        resolved.card.as_json()["body"]["elements"][1]["content"],
        "Saved: yes · Status: success"
    );
    assert_eq!(
        resolved.card.as_json()["body"]["elements"][0]["elements"][0]["default_value"],
        "Ship it"
    );
    assert_eq!(resolved.record, session.record());
    assert_eq!(resolved.record.source, source);
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&string("yes"))
    );
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("Ship it"))
    );
    assert_eq!(resolved.forms, session.snapshot().forms());
}

#[test]
fn mutation_tool_call_failure_stops_resumed_steps_and_retry_succeeds() {
    let channel = channel_with_tools(&["createTicket"]);
    let source = r#"$note = "before"
$saved = "no"
root = Root([actions, status])
actions = Actions([send])
send = Button("Send", Action([@Run(newTicket), @Set($saved, "yes"), @ToAssistant("Resumed")]))
status = Section("Saved: " + $saved + " · Status: " + newTicket.status + " · " + (newTicket.error == null ? "clean" : newTicket.error.code))
newTicket = Mutation("createTicket", {note: $note})
"#;
    let (mut session, opened) = channel.open_ready(&MessageRecord::new(source));
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    assert!(opened.effects.is_empty());

    let started = session.apply_action("root.children[0].items[0]");
    assert!(started.diagnostics.is_empty(), "{:?}", started.diagnostics);
    assert!(started.events.is_empty());
    let requests = tool_requests(&started.effects);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].tool(), "createTicket");
    assert_eq!(requests[0].kind(), ToolKind::Mutation);
    let request_id = requests[0].request_id();
    assert_eq!(
        started.card.as_json()["body"]["elements"][1]["content"],
        "Saved: no · Status: loading · clean"
    );

    let failed = session.dispatch_command(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Error(ToolError::new("upstream down").with_code("mcp-error")),
    });
    assert!(failed.effects.is_empty(), "{:?}", failed.effects);
    assert!(
        failed.events.is_empty(),
        "steps after the failed mutation must not run: {:?}",
        failed.events
    );
    assert_eq!(failed.diagnostics.len(), 1, "{:?}", failed.diagnostics);
    let diagnostic = &failed.diagnostics[0];
    assert_eq!(diagnostic.source(), DiagnosticSource::Mutation);
    assert_eq!(diagnostic.code(), "mcp-error");
    assert_eq!(diagnostic.statement_id(), Some("newTicket"));
    assert_eq!(diagnostic.tool_name(), Some("createTicket"));
    assert_eq!(diagnostic.message(), "upstream down");
    assert_eq!(
        session
            .snapshot()
            .mutation_status("newTicket")
            .expect("mutation")
            .status(),
        MutationState::Error
    );
    assert_eq!(
        failed.card.as_json()["body"]["elements"][1]["content"],
        "Saved: no · Status: error · mcp-error"
    );
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&string("no"))
    );
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("before"))
    );
    assert_eq!(
        failed.record, started.record,
        "failed mutation must not persist resumed step writes"
    );
    assert_eq!(failed.record, session.record());

    let retried = session.apply_action("root.children[0].items[0]");
    let retry_requests = tool_requests(&retried.effects);
    assert_eq!(retry_requests.len(), 1);
    assert_ne!(retry_requests[0].request_id(), request_id);
    assert!(retried.events.is_empty());

    let recovered = session.dispatch_command(Command::ResolveTool {
        request_id: retry_requests[0].request_id(),
        outcome: ToolOutcome::Success(Value::Null),
    });
    assert!(
        recovered.diagnostics.is_empty(),
        "{:?}",
        recovered.diagnostics
    );
    assert!(recovered.effects.is_empty());
    assert_eq!(recovered.events.len(), 1);
    let event = &recovered.events[0];
    assert_eq!(
        event.kind(),
        &HostEventKind::ContinueConversation {
            message: "Resumed".to_owned(),
            context: None,
        }
    );
    assert_eq!(event.form_name(), None);
    assert_eq!(event.form_state().get("$saved"), Some(&string("yes")));
    assert_eq!(event.form_state().get("$note"), Some(&string("before")));
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&string("yes"))
    );
    assert_eq!(
        recovered.card.as_json()["body"]["elements"][1]["content"],
        "Saved: yes · Status: success · clean"
    );
    assert_eq!(recovered.record, session.record());
    assert_eq!(recovered.forms, session.snapshot().forms());
}

#[test]
fn host_events_expose_form_and_page_formatting_inputs() {
    let source = r#"$mode = "docs"
$note = "old"
$score = 2
$team = "core"
$email = "a@b.co"
root = Root([noteField, scoreField, teamField, actions, frm])
noteField = TextInput("Note", $note)
scoreField = NumberInput("Score", $score)
teamField = Select("Team", $team, [Option("core", "Core"), Option("web", "Web")])
actions = Actions([ask, docs])
ask = Button("Ask", Action([@Set($note, "new"), @ToAssistant("Save", {mode: $mode, count: $score})]))
docs = Button("Docs", @OpenUrl("https://example.com"))
frm = Form("contact", "Send", [TextInput("Email", $email)], Action([@ToAssistant("Contact")]))
"#;
    let (mut session, opened) = ready_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);

    let changed = session.apply_interaction(Interaction {
        action_id: Some("root.children[1]".to_owned()),
        value: Some(number(5.0)),
        patch: None,
    });
    assert!(changed.diagnostics.is_empty(), "{:?}", changed.diagnostics);
    assert_eq!(session.snapshot().state().get("$score"), Some(&number(5.0)));

    let asked = session.apply_action("root.children[3].items[0]");
    assert!(asked.diagnostics.is_empty(), "{:?}", asked.diagnostics);
    assert_eq!(asked.events.len(), 1);
    let event = &asked.events[0];
    assert_eq!(
        event.kind(),
        &HostEventKind::ContinueConversation {
            message: "Save".to_owned(),
            context: Some(object(vec![
                ("mode", string("docs")),
                ("count", number(5.0))
            ])),
        }
    );
    assert_eq!(event.form_name(), None);
    let page_state = event.form_state();
    assert_eq!(page_state.get("$mode"), Some(&string("docs")));
    assert_eq!(page_state.get("$note"), Some(&string("new")));
    assert_eq!(page_state.get("$score"), Some(&number(5.0)));
    assert_eq!(page_state.get("$team"), Some(&string("core")));
    assert_eq!(page_state.get("$email"), Some(&string("a@b.co")));
    assert_eq!(
        page_state.get("note"),
        Some(&form_entry(string("new"), "text"))
    );
    assert_eq!(
        page_state.get("score"),
        Some(&form_entry(number(5.0), "number"))
    );
    assert_eq!(
        page_state.get("team"),
        Some(&form_entry(string("core"), "select"))
    );
    assert!(
        page_state.get("email").is_none(),
        "form-scoped fields belong only to their form event state: {page_state:?}"
    );
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("new"))
    );

    let docs = session.apply_action("root.children[3].items[1]");
    assert!(docs.diagnostics.is_empty(), "{:?}", docs.diagnostics);
    assert_eq!(docs.events.len(), 1);
    assert_eq!(
        docs.events[0].kind(),
        &HostEventKind::OpenUrl {
            url: "https://example.com".to_owned(),
        }
    );
    assert_eq!(docs.events[0].form_name(), None);
    assert_eq!(
        docs.events[0].form_state().get("$note"),
        Some(&string("new"))
    );

    let submitted =
        session.submit_form("root.children[4]", patch(vec![("email", string("z@y.co"))]));
    assert!(
        submitted.diagnostics.is_empty(),
        "{:?}",
        submitted.diagnostics
    );
    assert_eq!(submitted.events.len(), 1);
    let event = &submitted.events[0];
    assert_eq!(
        event.kind(),
        &HostEventKind::ContinueConversation {
            message: "Contact".to_owned(),
            context: None,
        }
    );
    assert_eq!(event.form_name(), Some("contact"));
    assert_eq!(event.form_state().keys().collect::<Vec<_>>(), ["email"]);
    assert_eq!(
        event.form_state().get("email"),
        Some(&form_entry(string("z@y.co"), "text"))
    );
    assert_eq!(
        session.snapshot().state().get("$email"),
        Some(&string("z@y.co"))
    );
    assert_eq!(
        session.snapshot().state().get("$note"),
        Some(&string("new"))
    );
    assert_eq!(submitted.record, session.record());
    assert_eq!(submitted.forms, session.snapshot().forms());
}
