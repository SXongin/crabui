//! Runnable host integration flow for `crabui-channel-feishu`.
//!
//! This standard-library-only example walks the complete host loop with
//! assertions: prompt and channel setup, debounced streaming previews, final
//! render, query tool resolution, record persistence and reopen, callback
//! decoding and interaction application, mutation success/failure resolution,
//! host-event formatting, and card validation. Card delivery is a host-side
//! stub with comments; no network, async runtime, timer, or storage dependency
//! is used.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use crabui_channel_feishu::{
    Command, DiagnosticSource, FeishuCard, FeishuChannel, FeishuConfig, FeishuSession, HostEffect,
    HostEvent, HostEventKind, MessageRecord, MutationState, Number, Object, PromptOptions,
    RenderResult, ToolCatalog, ToolDescriptor, ToolError, ToolKind, ToolOutcome, ToolRequest,
    Value, decode_card_action, feishu_system_prompt, validate_feishu,
};
use serde_json::json;

const PREVIEW_CHUNK_1: &str = r#"$title = "Checkout latency"
$points = 3
$team = "core"
$ack = "no"
$saved = "no"
issues = Query("listIssues", {team: $team}, {open: 0, latest: "none"})
created = Mutation("createTicket", {title: $title, points: $points, team: $team})
header = Header("Release dashboard")
summary = Section("Team: " + $team + " · Ack: " + $ack + " · Saved: " + $saved + " · Ticket: " + created.status)
status = Section("Open issues: " + issues.open + " · Latest: " + issues.latest)
root = Root([header, summary, status, form, actions])
"#;

const PREVIEW_CHUNK_2: &str = r#"form = Form("New ticket", "Create", [TextInput("Title", $title), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")])], Action([@Run(created), @Set($saved, "yes"), @ToAssistant("Created ticket", {points: $points})]))
"#;

const PREVIEW_CHUNK_3: &str = r#"ackButton = Button("Acknowledge", Action([@Set($ack, "yes"), @ToAssistant("Acknowledged", {team: $team}), @OpenUrl("https://example.com/releases")]))
docsButton = LinkButton("Docs", "https://example.com/docs")
actions = Actions([ackButton, docsButton])
"#;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct MessageKey {
    chat_id: String,
    message_id: String,
}

impl MessageKey {
    fn new(chat_id: &str, message_id: &str) -> Self {
        Self {
            chat_id: chat_id.to_owned(),
            message_id: message_id.to_owned(),
        }
    }
}

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn number(value: f64) -> Value {
    Value::Number(Number::new(value).expect("example numbers are finite"))
}

fn object(entries: Vec<(&str, Value)>) -> Object {
    let mut object = Object::new();
    for (key, value) in entries {
        object.insert(key, value);
    }
    object
}

fn gate_card(stage: &str, card: &FeishuCard) {
    if let Err(errors) = validate_feishu(card) {
        panic!("{stage} card failed validate_feishu: {errors}");
    }
}

fn deliver_card_stub(operation: &str, card: &FeishuCard) {
    gate_card(operation, card);
    let compact = serde_json::to_string(card.as_json()).expect("card JSON serializes");
    // Host seam: send a new `interactive` message or patch the existing
    // message/card through the host's Feishu API client. This example stays
    // offline and standard-library-only, so delivery is represented by this
    // stub and a log line.
    println!(
        "[card] {operation}: {} bytes, notification={:?}",
        compact.len(),
        card.fallback_text()
    );
}

fn tool_requests(effects: &[HostEffect]) -> Vec<ToolRequest> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::ToolCall(request) => Some(request.clone()),
            HostEffect::Refresh(schedule) => {
                // Host seam: own the timer for this RefreshSchedule and call
                // `Command::Refresh` when it fires; replace the timer when a
                // new generation arrives.
                println!(
                    "[host] scheduled refresh for {} every {}s (generation {})",
                    schedule.query(),
                    schedule.interval_seconds(),
                    schedule.generation()
                );
                None
            }
        })
        .collect()
}

fn resolve_query_requests(
    session: &mut FeishuSession,
    requests: &[ToolRequest],
) -> Option<RenderResult> {
    let mut latest = None;
    for request in requests {
        if request.kind() != ToolKind::Query {
            continue;
        }
        let resolved = session.dispatch_command(Command::ResolveTool {
            request_id: request.request_id(),
            outcome: fake_tool_call(request),
        });
        gate_card("query resolution", &resolved.card);
        assert!(
            resolved
                .diagnostics
                .iter()
                .all(|diagnostic| diagnostic.source() == DiagnosticSource::Mutation),
            "query resolution produced unexpected diagnostics: {:?}",
            resolved.diagnostics
        );
        assert!(resolved.events.is_empty(), "{:?}", resolved.events);
        latest = Some(resolved);
    }
    latest
}

fn fake_tool_call(request: &ToolRequest) -> ToolOutcome {
    match request.tool() {
        "listIssues" => {
            let team = match request.arguments().get("team") {
                Some(Value::String(team)) => team.clone(),
                _ => "unknown".to_owned(),
            };
            ToolOutcome::Success(Value::Object(object(vec![
                ("open", number(7.0)),
                ("latest", string(&format!("{team}: checkout latency"))),
            ])))
        }
        "createTicket" => ToolOutcome::Success(Value::Object(object(vec![
            ("id", number(77.0)),
            ("status", string("created")),
        ]))),
        other => ToolOutcome::Error(ToolError::new(format!("unknown fake tool {other}"))),
    }
}

fn format_value(value: &Value) -> String {
    serde_json::to_string(value).expect("Value always serializes")
}

fn format_object(object: &Object) -> String {
    serde_json::to_string(object).expect("Object always serializes")
}

fn format_host_event_kind(kind: &HostEventKind) -> String {
    match kind {
        HostEventKind::ContinueConversation { message, context } => match context {
            Some(context) => format!(
                "assistant message: {message} | context: {}",
                format_value(context)
            ),
            None => format!("assistant message: {message}"),
        },
        HostEventKind::OpenUrl { url } => format!("open url: {url}"),
        HostEventKind::CustomAction { name, params } => {
            format!("custom action: {name} | params: {}", format_object(params))
        }
    }
}

fn format_host_event(event: &HostEvent) -> String {
    let mut text = format_host_event_kind(event.kind());
    if let Some(form_name) = event.form_name() {
        text.push_str(&format!(" | form: {form_name}"));
    }
    if !event.form_state().is_empty() {
        text.push_str(&format!(
            " | form_state: {}",
            format_object(event.form_state())
        ));
    }
    text
}

fn main() {
    // 1. Prompt and channel setup. The prompt teaches the Feishu library plus
    //    the same tool catalog the host will execute.
    let prompt = feishu_system_prompt(
        &PromptOptions::default().tools([
            ToolDescriptor::new("listIssues")
                .description("List open issues for a team.")
                .output_schema(json!({
                    "type": "object",
                    "properties": {
                        "open": { "type": "number" },
                        "latest": { "type": "string" }
                    }
                })),
            ToolDescriptor::new("createTicket")
                .description("Create a ticket with a title, points, and team.")
                .input_schema(json!({
                    "type": "object",
                    "required": ["title", "points", "team"]
                })),
        ]),
    );
    assert!(prompt.contains("listIssues"));
    assert!(prompt.contains("createTicket"));
    assert!(prompt.contains("Everything renders into ONE Feishu card"));
    assert!(prompt.contains("Reference Query results using the exact field names"));

    let mut config = FeishuConfig::default();
    config.tools = ToolCatalog::from_iter(["listIssues", "createTicket"]);
    let channel = FeishuChannel::new(config).expect("Feishu channel constructs");

    // Host-owned persistence: records keyed by chat + message id, and live
    // sessions kept in memory under the same key.
    let key = MessageKey::new("oc_demo_release_room", "om_demo_dashboard");
    let mut records: HashMap<MessageKey, MessageRecord> = HashMap::new();
    let mut sessions: HashMap<MessageKey, FeishuSession> = HashMap::new();

    // 2. Streaming previews. Each chunk renders a quiet Streaming snapshot;
    //    the host debounces card patches (~500 ms) and may skip unchanged
    //    cards.
    let (session, initial) = channel.open_streaming();
    sessions.insert(key.clone(), session);
    gate_card("initial streaming", &initial.card);
    assert_eq!(initial.card.fallback_text(), "…");
    assert!(initial.effects.is_empty());
    assert!(initial.events.is_empty());

    let mut full_source = String::new();
    let mut last_preview: Option<FeishuCard> = None;
    for (index, chunk) in [PREVIEW_CHUNK_1, PREVIEW_CHUNK_2, PREVIEW_CHUNK_3]
        .into_iter()
        .enumerate()
    {
        full_source.push_str(chunk);
        let preview = {
            let session = sessions.get_mut(&key).expect("live streaming session");
            session.push_source(chunk)
        };
        gate_card("streaming preview", &preview.card);
        if last_preview.as_ref() != Some(&preview.card) {
            deliver_card_stub(&format!("preview patch {}", index + 1), &preview.card);
        }
        last_preview = Some(preview.card.clone());
        assert_eq!(preview.record.source, full_source);
        assert_eq!(preview.card.fallback_text(), "Release dashboard");
        assert!(preview.effects.is_empty(), "{:?}", preview.effects);
        assert!(preview.events.is_empty(), "{:?}", preview.events);
        assert!(preview.diagnostics.is_empty(), "{:?}", preview.diagnostics);
        println!(
            "[host] debounced preview {} ({} source bytes)",
            index + 1,
            full_source.len()
        );
    }

    // 3. Finish promotes the session to Ready and starts live Queries.
    let finished = {
        let session = sessions.get_mut(&key).expect("live session");
        session.finish_source()
    };
    gate_card("finished card", &finished.card);
    assert_eq!(finished.record.source, full_source);
    assert!(
        finished.diagnostics.is_empty(),
        "{:?}",
        finished.diagnostics
    );
    assert!(finished.events.is_empty());
    let query_requests = tool_requests(&finished.effects);
    assert_eq!(query_requests.len(), 1);
    let query_request = query_requests[0].clone();
    assert_eq!(query_request.tool(), "listIssues");
    assert_eq!(query_request.kind(), ToolKind::Query);
    assert_eq!(query_request.arguments().get("team"), Some(&string("core")));
    println!(
        "[host] executing query {} request {}",
        query_request.tool(),
        query_request.request_id()
    );

    // 4. Execute the fake tool and resolve the Query request.
    let resolved_query = {
        let session = sessions.get_mut(&key).expect("live session");
        session.dispatch_command(Command::ResolveTool {
            request_id: query_request.request_id(),
            outcome: fake_tool_call(&query_request),
        })
    };
    gate_card("query resolved", &resolved_query.card);
    assert!(
        resolved_query.diagnostics.is_empty(),
        "{:?}",
        resolved_query.diagnostics
    );
    assert!(resolved_query.effects.is_empty());
    assert!(resolved_query.events.is_empty());
    assert_eq!(
        resolved_query.card.as_json()["body"]["elements"][1]["content"],
        "Open issues: 7 · Latest: core: checkout latency"
    );

    // 5. Persist the record (serialized form round-trips) and keep the live
    //    session in the host map.
    records.insert(key.clone(), resolved_query.record.clone());
    let persisted = serde_json::to_string(records.get(&key).expect("stored record"))
        .expect("record serializes");
    let restored: MessageRecord = serde_json::from_str(&persisted).expect("record deserializes");
    assert_eq!(&restored, records.get(&key).expect("stored record"));
    assert_eq!(restored.source, full_source);

    // 6. Evict the live session, reopen from the stored record, and observe
    //    reissued Query effects.
    sessions.remove(&key);
    let (reopened, reopened_result) = channel.open_ready(&restored);
    sessions.insert(key.clone(), reopened);
    gate_card("reopened card", &reopened_result.card);
    assert!(
        reopened_result.diagnostics.is_empty(),
        "{:?}",
        reopened_result.diagnostics
    );
    assert_eq!(reopened_result.record.source, full_source);
    assert_eq!(
        reopened_result.record.state,
        sessions.get(&key).expect("reopened session").record().state
    );
    assert_eq!(
        sessions
            .get(&key)
            .expect("reopened session")
            .snapshot()
            .state()
            .get("$title"),
        Some(&string("Checkout latency"))
    );
    assert_eq!(
        reopened_result.card.as_json()["body"]["elements"][1]["content"],
        "Open issues: 0 · Latest: none"
    );
    let reissued_requests = tool_requests(&reopened_result.effects);
    assert_eq!(reissued_requests.len(), 1);
    let reissued_query = reissued_requests[0].clone();
    assert_eq!(reissued_query.tool(), "listIssues");
    assert_eq!(reissued_query.kind(), ToolKind::Query);
    let reissued_resolved = {
        let session = sessions.get_mut(&key).expect("reopened session");
        session.dispatch_command(Command::ResolveTool {
            request_id: reissued_query.request_id(),
            outcome: fake_tool_call(&reissued_query),
        })
    };
    gate_card("reissued query resolved", &reissued_resolved.card);
    assert!(
        reissued_resolved.diagnostics.is_empty(),
        "{:?}",
        reissued_resolved.diagnostics
    );
    assert_eq!(
        reissued_resolved.card.as_json()["body"]["elements"][1]["content"],
        "Open issues: 7 · Latest: core: checkout latency"
    );
    records.insert(key.clone(), reissued_resolved.record.clone());

    // 7a. Decode and apply a realistic button callback synchronously, then
    //     format its events for the host/model.
    let button_payload = json!({
        "schema": "2.0",
        "header": {
            "event_id": "evt_demo_button",
            "event_type": "card.action.trigger"
        },
        "event": {
            "operator": { "open_id": "ou_demo_user" },
            "token": "callback-token",
            "action": {
                "tag": "button",
                "name": "root.children[4].items[0]",
                "value": {
                    "actionId": "root.children[4].items[0]",
                    "cardId": "card-demo"
                }
            }
        }
    });
    let button_interaction = decode_card_action(&button_payload, &reissued_resolved.forms)
        .expect("button callback decodes");
    assert_eq!(
        button_interaction.action_id.as_deref(),
        Some("root.children[4].items[0]")
    );
    assert!(button_interaction.value.is_none());
    assert!(button_interaction.patch.is_none());
    let clicked = {
        let session = sessions.get_mut(&key).expect("live session");
        session.apply_interaction(button_interaction)
    };
    gate_card("button interaction", &clicked.card);
    assert!(clicked.diagnostics.is_empty(), "{:?}", clicked.diagnostics);
    assert!(clicked.effects.is_empty());
    assert_eq!(clicked.events.len(), 2);
    assert_eq!(
        clicked.events[0].kind(),
        &HostEventKind::ContinueConversation {
            message: "Acknowledged".to_owned(),
            context: Some(Value::Object(object(vec![("team", string("core"))]))),
        }
    );
    assert_eq!(
        clicked.events[1].kind(),
        &HostEventKind::OpenUrl {
            url: "https://example.com/releases".to_owned(),
        }
    );
    assert_eq!(
        clicked.card.as_json()["body"]["elements"][0]["content"],
        "Team: core · Ack: yes · Saved: no · Ticket: idle"
    );
    let formatted_click_events: Vec<String> =
        clicked.events.iter().map(format_host_event).collect();
    assert_eq!(formatted_click_events.len(), 2);
    assert!(
        formatted_click_events[0].starts_with("assistant message: Acknowledged"),
        "{:?}",
        formatted_click_events[0]
    );
    assert!(formatted_click_events[0].contains("context: {\"team\":\"core\"}"));
    assert!(formatted_click_events[1].starts_with("open url: https://example.com/releases"));
    for line in &formatted_click_events {
        println!("[host] event: {line}");
    }
    records.insert(key.clone(), clicked.record.clone());

    // Malformed callbacks are rejected with a deterministic CallbackError.
    let malformed = json!({
        "schema": "2.0",
        "event": { "action": { "tag": "button", "value": {} } }
    });
    let malformed_error = decode_card_action(&malformed, &clicked.forms)
        .expect_err("missing actionId must be rejected");
    assert_eq!(malformed_error.code(), "missing-action-id");
    println!("[host] malformed callback rejected: {malformed_error}");

    // 7b. Decode and apply a realistic form callback: field-name keys (without
    //     `$`), unknown keys filtered by the matching FormSpec, numeric
    //     coercion ("4,200"), then a Mutation tool call with failure resolution.
    let form_payload = json!({
        "schema": "2.0",
        "header": {
            "event_id": "evt_demo_form_1",
            "event_type": "card.action.trigger"
        },
        "event": {
            "operator": { "open_id": "ou_demo_user" },
            "token": "callback-token",
            "action": {
                "tag": "button",
                "name": "root.children[3]",
                "timezone": "UTC",
                "form_value": {
                    "title": "Card API regression",
                    "points": "4,200",
                    "team": "web",
                    "unknown": "dropped by form filter",
                    "$title": "dropped because keys are field names"
                }
            }
        }
    });
    let form_interaction =
        decode_card_action(&form_payload, &clicked.forms).expect("form callback decodes");
    assert_eq!(
        form_interaction.action_id.as_deref(),
        Some("root.children[3]")
    );
    assert!(form_interaction.value.is_none());
    let form_patch = form_interaction
        .patch
        .as_ref()
        .expect("form submit carries a patch");
    assert_eq!(
        form_patch.keys().collect::<Vec<_>>(),
        ["title", "points", "team"]
    );
    assert_eq!(
        form_patch.get("title"),
        Some(&string("Card API regression"))
    );
    assert_eq!(form_patch.get("points"), Some(&number(4200.0)));
    assert_eq!(form_patch.get("team"), Some(&string("web")));
    assert!(!form_patch.contains_key("unknown"));
    assert!(!form_patch.contains_key("$title"));

    let submitted = {
        let session = sessions.get_mut(&key).expect("live session");
        session.apply_interaction(form_interaction)
    };
    gate_card("form interaction", &submitted.card);
    assert!(
        submitted.diagnostics.is_empty(),
        "{:?}",
        submitted.diagnostics
    );
    assert!(
        submitted.events.is_empty(),
        "resumed steps wait for the mutation: {:?}",
        submitted.events
    );
    let submitted_requests = tool_requests(&submitted.effects);
    assert_eq!(
        submitted_requests
            .iter()
            .filter(|request| request.kind() == ToolKind::Mutation)
            .count(),
        1
    );
    let mutation_request = submitted_requests
        .iter()
        .find(|request| request.kind() == ToolKind::Mutation)
        .cloned()
        .expect("form submit starts the mutation");
    assert_eq!(mutation_request.tool(), "createTicket");
    assert_eq!(
        mutation_request.arguments().get("title"),
        Some(&string("Card API regression"))
    );
    assert_eq!(
        mutation_request.arguments().get("points"),
        Some(&number(4200.0))
    );
    assert_eq!(
        mutation_request.arguments().get("team"),
        Some(&string("web"))
    );
    {
        let snapshot = sessions.get(&key).expect("live session").snapshot();
        assert_eq!(
            snapshot.state().get("$title"),
            Some(&string("Card API regression"))
        );
        assert_eq!(snapshot.state().get("$points"), Some(&number(4200.0)));
        assert_eq!(snapshot.state().get("$team"), Some(&string("web")));
        assert_eq!(
            snapshot
                .mutation_status("created")
                .expect("mutation status")
                .status(),
            MutationState::Loading
        );
    }
    assert_eq!(
        submitted.card.as_json()["body"]["elements"][0]["content"],
        "Team: web · Ack: yes · Saved: no · Ticket: loading"
    );

    // Changing `$team` also refetches the team-scoped query; resolve that
    // query effect before resolving the mutation.
    let query_refetch = {
        let session = sessions.get_mut(&key).expect("live session");
        resolve_query_requests(session, &submitted_requests)
    };
    assert!(
        query_refetch.is_some(),
        "changing team should refetch the team-scoped query"
    );
    let refreshed = query_refetch.expect("query refetch result");
    assert_eq!(
        refreshed.card.as_json()["body"]["elements"][1]["content"],
        "Open issues: 7 · Latest: web: checkout latency"
    );

    // Mutation failure: the resumed action steps must not run.
    let failed = {
        let session = sessions.get_mut(&key).expect("live session");
        session.dispatch_command(Command::ResolveTool {
            request_id: mutation_request.request_id(),
            outcome: ToolOutcome::Error(
                ToolError::new("ticket service unavailable").with_code("mcp-error"),
            ),
        })
    };
    gate_card("mutation failed", &failed.card);
    assert!(
        failed.events.is_empty(),
        "failed mutation must not resume plan steps: {:?}",
        failed.events
    );
    assert_eq!(failed.diagnostics.len(), 1, "{:?}", failed.diagnostics);
    assert_eq!(failed.diagnostics[0].source(), DiagnosticSource::Mutation);
    assert_eq!(failed.diagnostics[0].code(), "mcp-error");
    assert_eq!(
        failed.diagnostics[0].message(),
        "ticket service unavailable"
    );
    assert_eq!(
        sessions
            .get(&key)
            .expect("live session")
            .snapshot()
            .state()
            .get("$saved"),
        Some(&string("no"))
    );
    assert_eq!(
        sessions
            .get(&key)
            .expect("live session")
            .snapshot()
            .mutation_status("created")
            .expect("mutation status")
            .status(),
        MutationState::Error
    );
    assert_eq!(
        failed.card.as_json()["body"]["elements"][0]["content"],
        "Team: web · Ack: yes · Saved: no · Ticket: error"
    );
    records.insert(key.clone(), failed.record.clone());

    // Retry with an invalid numeric field: decoding drops that patch key, so
    // the mutation keeps the previous `$points` value. Resolve it successfully
    // and observe the resumed action event.
    let retry_payload = json!({
        "schema": "2.0",
        "header": {
            "event_id": "evt_demo_form_2",
            "event_type": "card.action.trigger"
        },
        "event": {
            "operator": { "open_id": "ou_demo_user" },
            "token": "callback-token",
            "action": {
                "tag": "button",
                "value": { "actionId": "root.children[3]" },
                "form_value": {
                    "title": "Card API follow-up",
                    "points": "not-a-number",
                    "team": "core"
                }
            }
        }
    });
    let retry_interaction =
        decode_card_action(&retry_payload, &failed.forms).expect("retry form callback decodes");
    assert_eq!(
        retry_interaction.action_id.as_deref(),
        Some("root.children[3]")
    );
    let retry_patch = retry_interaction
        .patch
        .as_ref()
        .expect("retry form submit carries a patch");
    assert_eq!(retry_patch.keys().collect::<Vec<_>>(), ["title", "team"]);
    assert!(!retry_patch.contains_key("points"));
    let retried = {
        let session = sessions.get_mut(&key).expect("live session");
        session.apply_interaction(retry_interaction)
    };
    gate_card("retry form interaction", &retried.card);
    assert!(
        retried
            .diagnostics
            .iter()
            .all(
                |diagnostic| diagnostic.source() == DiagnosticSource::Mutation
                    && diagnostic.code() == "mcp-error"
            ),
        "unexpected diagnostics while retry loads: {:?}",
        retried.diagnostics
    );
    assert!(retried.events.is_empty());
    let retry_requests = tool_requests(&retried.effects);
    assert_eq!(
        retry_requests
            .iter()
            .filter(|request| request.kind() == ToolKind::Mutation)
            .count(),
        1
    );
    let retry_request = retry_requests
        .iter()
        .find(|request| request.kind() == ToolKind::Mutation)
        .cloned()
        .expect("retry starts the mutation");
    assert_eq!(retry_request.tool(), "createTicket");
    assert_eq!(
        retry_request.arguments().get("title"),
        Some(&string("Card API follow-up"))
    );
    assert_eq!(
        retry_request.arguments().get("points"),
        Some(&number(4200.0)),
        "invalid numeric field keeps the previous value"
    );
    assert_eq!(retry_request.arguments().get("team"), Some(&string("core")));
    assert_ne!(retry_request.request_id(), mutation_request.request_id());

    let retry_refetch = {
        let session = sessions.get_mut(&key).expect("live session");
        resolve_query_requests(session, &retry_requests)
    };
    assert!(
        retry_refetch.is_some(),
        "changing team back should refetch the team-scoped query"
    );

    let succeeded = {
        let session = sessions.get_mut(&key).expect("live session");
        session.dispatch_command(Command::ResolveTool {
            request_id: retry_request.request_id(),
            outcome: fake_tool_call(&retry_request),
        })
    };
    gate_card("mutation succeeded", &succeeded.card);
    assert!(
        succeeded.diagnostics.is_empty(),
        "{:?}",
        succeeded.diagnostics
    );
    assert!(succeeded.effects.is_empty());
    assert_eq!(succeeded.events.len(), 1);
    let success_event = &succeeded.events[0];
    assert_eq!(
        success_event.kind(),
        &HostEventKind::ContinueConversation {
            message: "Created ticket".to_owned(),
            context: Some(Value::Object(object(vec![("points", number(4200.0))]))),
        }
    );
    assert_eq!(success_event.form_name(), Some("New ticket"));
    assert_eq!(
        success_event.form_state().keys().collect::<Vec<_>>(),
        ["title", "points", "team"]
    );
    assert_eq!(
        success_event.form_state().get("points"),
        Some(&Value::Object(object(vec![
            ("value", number(4200.0)),
            ("componentType", string("number")),
        ])))
    );
    assert_eq!(
        succeeded.card.as_json()["body"]["elements"][0]["content"],
        "Team: core · Ack: yes · Saved: yes · Ticket: success"
    );
    assert_eq!(
        sessions
            .get(&key)
            .expect("live session")
            .snapshot()
            .state()
            .get("$saved"),
        Some(&string("yes"))
    );
    let formatted_success_event = format_host_event(success_event);
    assert!(formatted_success_event.contains("assistant message: Created ticket"));
    assert!(formatted_success_event.contains("form: New ticket"));
    assert!(formatted_success_event.contains("\"points\":4200"));
    println!("[host] event: {formatted_success_event}");
    // The built-in Feishu library emits ContinueConversation and OpenUrl; keep
    // the formatter total for CustomAction as well for libraries with custom
    // actions.
    assert_eq!(
        format_host_event_kind(&HostEventKind::CustomAction {
            name: "ShowToast".to_owned(),
            params: object(vec![("message", string("Ticket saved"))]),
        }),
        "custom action: ShowToast | params: {\"message\":\"Ticket saved\"}"
    );

    // 8. Persist the final record; the host store remains the only state kept
    //    outside the live session map.
    records.insert(key.clone(), succeeded.record.clone());
    let final_record = records.get(&key).expect("final record");
    assert_eq!(final_record.source, full_source);
    let final_json = serde_json::to_string(final_record).expect("final record serializes");
    let restored_final: MessageRecord =
        serde_json::from_str(&final_json).expect("final record deserializes");
    assert_eq!(&restored_final, final_record);
    println!(
        "[host] done: {} persisted records, {} live sessions",
        records.len(),
        sessions.len()
    );
}
