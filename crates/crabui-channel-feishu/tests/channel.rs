//! Public-API tests for the Feishu channel, sessions, and record lifecycle.

use crabui_channel_feishu::{
    FeishuChannel, FeishuConfig, HostEffect, Limits, MessageRecord, PersistedMessageState,
    RuntimeMode, ToolCatalog,
};

fn assert_send_sync<T: Send + Sync>() {}

fn channel_with_tools(tools: &[&str]) -> FeishuChannel {
    let mut config = FeishuConfig::default();
    config.tools = ToolCatalog::from_iter(tools.iter().copied());
    FeishuChannel::new(config).expect("Feishu channel must construct")
}

#[test]
fn crate_root_reexports_core_types_used_by_channel_signatures() {
    let _: Option<FeishuChannel> = None;
    let _: Option<crabui_channel_feishu::FeishuSession> = None;
    let _: Option<crabui_channel_feishu::FeishuCard> = None;
    let _: Option<crabui_channel_feishu::RenderResult> = None;
    let _: Option<crabui_channel_feishu::Interaction> = None;
    let _: Option<crabui_channel_feishu::MessageRecord> = None;
    let _: Option<crabui_channel_feishu::Value> = None;
    let _: Option<crabui_channel_feishu::Object> = None;
    let _: Option<crabui_channel_feishu::PersistedMessageState> = None;
    let _: Option<crabui_channel_feishu::HostEffect> = None;
    let _: Option<crabui_channel_feishu::HostEvent> = None;
    let _: Option<crabui_channel_feishu::HostEventKind> = None;
    let _: Option<crabui_channel_feishu::Command> = None;
    let _: Option<crabui_channel_feishu::InstancePath> = None;
    let _: Option<crabui_channel_feishu::RequestId> = None;
    let _: Option<crabui_channel_feishu::ToolCatalog> = None;
    let _: Option<crabui_channel_feishu::ToolKind> = None;
    let _: Option<crabui_channel_feishu::ToolOutcome> = None;
    let _: Option<crabui_channel_feishu::ToolError> = None;
    let _: Option<crabui_channel_feishu::RefreshSchedule> = None;
    let _: Option<crabui_channel_feishu::CustomFunctions> = None;
    let _: Option<Box<dyn crabui_channel_feishu::CustomFunction + Send + Sync>> = None;
    let _: Option<crabui_channel_feishu::CustomFunctionError> = None;
    let _: Option<crabui_channel_feishu::Limits> = None;
    let _: Option<crabui_channel_feishu::RuntimeProfile> = None;
    let _: Option<crabui_channel_feishu::FormSpec> = None;
    let _: Option<crabui_channel_feishu::FormFieldSpec> = None;
    let _: Option<crabui_channel_feishu::Diagnostic> = None;
    let _: Option<crabui_channel_feishu::DiagnosticSource> = None;
    let _: Option<crabui_channel_feishu::RuntimeSnapshot> = None;
    let _: Option<crabui_channel_feishu::RuntimeMode> = None;
    let _: Option<crabui_channel_feishu::RuntimeOutcome> = None;
    let _: Option<crabui_channel_feishu::ConfigError> = None;
    let _: Option<crabui_channel_feishu::FormValidationIssue> = None;
    let _: Option<crabui_channel_feishu::ValidationIssue> = None;
    let _: Option<crabui_channel_feishu::ValidationErrors> = None;
    let _: Option<crabui_channel_feishu::ValidatedLibrary> = None;
    let _: Option<crabui_channel_feishu::LibrarySpec> = None;
    let _: Option<crabui_channel_feishu::PromptOptions> = None;
    let _: Option<crabui_channel_feishu::ToolDescriptor> = None;
}

#[test]
fn channel_config_default_is_neutral_and_channel_is_send_sync() {
    assert_send_sync::<FeishuChannel>();

    let config = FeishuConfig::default();
    assert!(config.tools.is_empty());
    assert!(config.custom_functions.is_empty());
    assert_eq!(config.limits, Limits::default());

    let channel = FeishuChannel::new(config).expect("default config is valid");
    assert!(format!("{channel:?}").contains("FeishuChannel"));
}

#[test]
fn open_streaming_returns_neutral_initial_card_and_streaming_preview() {
    let channel = channel_with_tools(&[]);
    let (mut session, initial) = channel.open_streaming();

    assert_eq!(initial.card.as_json()["schema"], "2.0");
    assert_eq!(initial.card.fallback_text(), "…");
    assert_eq!(initial.record.source, "");
    assert_eq!(initial.record.state, PersistedMessageState::default());
    assert!(initial.effects.is_empty());
    assert!(initial.events.is_empty());
    assert!(initial.diagnostics.is_empty());
    assert!(initial.forms.is_empty());
    assert_eq!(session.snapshot().mode(), RuntimeMode::Streaming);

    let pushed = session.push_source("root = Root([])");
    assert_eq!(pushed.record.source, "root = Root([])");
    assert!(pushed.effects.is_empty());
    assert!(pushed.events.is_empty());
    assert!(pushed.diagnostics.is_empty());
    assert_eq!(session.record(), pushed.record);

    let finished = session.finish_source();
    assert_eq!(session.snapshot().mode(), RuntimeMode::Ready);
    assert_eq!(finished.record.source, "root = Root([])");
    assert_eq!(session.record(), finished.record);
}

#[test]
fn finish_source_promotes_and_starts_queries_with_effects() {
    let channel = channel_with_tools(&["fetch"]);
    let (mut session, _) = channel.open_streaming();
    session.push_source("root = Root([])\nitems = Query(\"fetch\", {}, {n: 1})");

    let finished = session.finish_source();
    assert_eq!(session.snapshot().mode(), RuntimeMode::Ready);
    assert_eq!(
        finished.record.source,
        "root = Root([])\nitems = Query(\"fetch\", {}, {n: 1})"
    );
    let tool_calls = finished
        .effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::ToolCall(request) => Some(request.tool()),
            HostEffect::Refresh(_) => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(tool_calls, ["fetch"]);
    assert!(finished.diagnostics.is_empty());
}

#[test]
fn streaming_preview_implicitly_closes_and_suppresses_pending_diagnostics() {
    let channel = channel_with_tools(&["fetch"]);
    let (mut session, _) = channel.open_streaming();

    let first = session.push_source("root = Root([s])\ns = Section(\"hel");
    assert_eq!(first.record.source, "root = Root([s])\ns = Section(\"hel");
    assert_eq!(
        first.card.as_json()["body"]["elements"][0]["content"],
        "hel"
    );
    assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
    assert!(first.effects.is_empty());
    assert!(first.events.is_empty());

    let second = session.push_source("lo\")\nitems = Query(\"fetch\", {}, {n: 1})");
    assert_eq!(
        second.card.as_json()["body"]["elements"][0]["content"],
        "hello"
    );
    assert!(second.diagnostics.is_empty(), "{:?}", second.diagnostics);
    assert!(second.effects.is_empty());
    assert!(second.events.is_empty());

    let (mut invalid, _) = channel.open_streaming();
    let pending = invalid.push_source("root = Root([s])\ns = Section(123)");
    assert!(pending.diagnostics.is_empty(), "{:?}", pending.diagnostics);
    assert!(invalid.snapshot().diagnostics().is_empty());
    let finished = invalid.finish_source();
    assert!(
        finished
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "type-mismatch"),
        "{:?}",
        finished.diagnostics
    );
}

#[test]
fn host_persists_serialized_record_and_reopens_without_a_store() {
    let channel = channel_with_tools(&["fetch"]);
    let source = "$count = 1\nroot = Root([input])\ninput = NumberInput(\"Count\", $count)\nitems = Query(\"fetch\", {n: $count}, {n: 0})";
    let (mut session, opened) = channel.open_ready(&MessageRecord::new(source));
    let pushed = session.apply_interaction(crabui_channel_feishu::Interaction {
        action_id: Some("root.children[0]".to_owned()),
        value: Some(crabui_channel_feishu::Value::Number(
            crabui_channel_feishu::Number::new(6.0).expect("finite"),
        )),
        patch: None,
    });
    assert!(pushed.diagnostics.is_empty(), "{:?}", pushed.diagnostics);
    assert!(opened.effects.iter().any(|effect| matches!(
        effect,
        HostEffect::ToolCall(request) if request.tool() == "fetch"
    )));

    let serialized = serde_json::to_string(&pushed.record).expect("record serializes");
    let restored: MessageRecord = serde_json::from_str(&serialized).expect("record deserializes");
    assert_eq!(restored, pushed.record);

    let (reopened, result) = channel.open_ready(&restored);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(
        result.card.as_json()["body"]["elements"][0]["default_value"],
        "6"
    );
    assert_eq!(reopened.record().state, restored.state);
    let calls = result
        .effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::ToolCall(request) => Some(request),
            HostEffect::Refresh(_) => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].arguments().get("n"),
        Some(&crabui_channel_feishu::Value::Number(
            crabui_channel_feishu::Number::new(6.0).expect("finite"),
        ))
    );
}

#[test]
fn open_ready_reopens_record_and_reissues_queries() {
    let channel = channel_with_tools(&["fetch"]);
    let source = "$count = 1\nroot = Root([])\nitems = Query(\"fetch\", {}, {n: $count})";
    let record = MessageRecord::new(source);
    let repeated = MessageRecord::new(source);

    let (session, result) = channel.open_ready(&record);
    assert_eq!(session.snapshot().mode(), RuntimeMode::Ready);
    assert_eq!(result.record.source, source);
    assert_eq!(result.record.state, session.record().state);
    assert_eq!(record, repeated);

    let tool_calls = result
        .effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::ToolCall(request) => Some(request.tool()),
            HostEffect::Refresh(_) => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(tool_calls, ["fetch"]);
    assert!(result.diagnostics.is_empty());
}
