//! Shared helpers for the Feishu channel integration tests.

use std::path::{Path, PathBuf};

use crabui_channel_feishu::{
    Diagnostic, DiagnosticSource, FeishuChannel, FeishuConfig, FeishuSession, HostEffect,
    MessageRecord, Number, Object, RenderResult, ToolCatalog, ToolRequest, Value,
};

/// Returns the path of a checked-in golden file under `tests/golden/`.
pub fn golden_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(name)
}

/// Reads a checked-in golden file, panicking with its path on failure.
pub fn read_golden(name: &str) -> String {
    let path = golden_path(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("failed to read golden {}: {error}", path.display()))
}

/// Builds a channel with the given host tool catalog.
pub fn channel_with_tools(tools: &[&str]) -> FeishuChannel {
    let mut config = FeishuConfig::default();
    config.tools = ToolCatalog::from_iter(tools.iter().copied());
    FeishuChannel::new(config).expect("channel constructs")
}

/// Opens a Ready session with an empty tool catalog.
pub fn ready_session(source: &str) -> (FeishuSession, RenderResult) {
    let channel = channel_with_tools(&[]);
    channel.open_ready(&MessageRecord::new(source))
}

/// Wraps a string as a channel value.
pub fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

/// Wraps a finite number as a channel value.
pub fn number(value: f64) -> Value {
    Value::Number(Number::new(value).expect("finite"))
}

/// Builds an ordered object from key/value entries.
pub fn patch(entries: Vec<(&str, Value)>) -> Object {
    let mut object = Object::new();
    for (key, value) in entries {
        object.insert(key, value);
    }
    object
}

/// Tool-call requests in deterministic effect order.
pub fn tool_requests(effects: &[HostEffect]) -> Vec<&ToolRequest> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::ToolCall(request) => Some(request),
            HostEffect::Refresh(_) => None,
        })
        .collect()
}

/// Asserts a diagnostic is a runtime `runtime-error`.
pub fn assert_runtime_error(diagnostic: &Diagnostic) {
    assert_eq!(diagnostic.source(), DiagnosticSource::Runtime);
    assert_eq!(diagnostic.code(), "runtime-error");
}
