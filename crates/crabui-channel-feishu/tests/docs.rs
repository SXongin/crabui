//! Repository documentation contract checks for the Feishu host handoff.

use std::path::{Path, PathBuf};

fn repo_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative)
}

fn read_repo(relative: &str) -> String {
    let path = repo_path(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()))
}

#[test]
fn host_integration_guide_maps_handoff_responsibilities() {
    let guide = read_repo("docs/host-integration.md");

    for required in [
        "## Host-owned responsibilities",
        "## Reading the runnable example",
        "## Adopting in cola",
        "crates/crabui-channel-feishu/examples/host_flow.rs",
        "MessageRecord",
        "source",
        "state",
        "chat",
        "message",
        "FeishuSession",
        "3-second",
        "decode_card_action",
        "apply_interaction",
        "CallbackError",
        "500 ms",
        "debounce",
        "open_streaming",
        "push_source",
        "finish_source",
        "open_ready",
        "HostEffect::ToolCall",
        "Command::ResolveTool",
        "ToolOutcome",
        "RefreshSchedule",
        "Command::Refresh",
        "HostEvent",
        "ContinueConversation",
        "OpenUrl",
        "CustomAction",
        "validate_feishu",
        "FeishuCard",
        "fallback_text",
    ] {
        assert!(
            guide.contains(required),
            "host integration guide must cover {required:?}"
        );
    }
}
