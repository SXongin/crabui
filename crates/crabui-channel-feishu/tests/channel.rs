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
