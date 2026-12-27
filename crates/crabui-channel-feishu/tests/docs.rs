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

#[test]
fn root_readme_documentation_list_links_host_integration_guide() {
    let readme = read_repo("README.md");
    let documentation = readme
        .split("## Documentation")
        .nth(1)
        .expect("root README must have a Documentation section");
    assert!(
        documentation
            .lines()
            .any(|line| line.contains("](docs/host-integration.md)")),
        "root README Documentation list must link docs/host-integration.md"
    );
    assert!(documentation.contains("docs/design.md"));
    assert!(documentation.contains("docs/feishu.md"));
}

#[test]
fn feishu_crate_readme_describes_the_implemented_channel() {
    let readme = read_repo("crates/crabui-channel-feishu/README.md");
    assert!(!readme.contains("placeholder"));
    assert!(!readme.contains("not implemented yet"));
    for required in [
        "feishu_library",
        "feishu_system_prompt",
        "FeishuChannel",
        "FeishuSession",
        "MessageRecord",
        "decode_card_action",
        "validate_feishu",
        "docs/host-integration.md",
        "host_flow.rs",
    ] {
        assert!(
            readme.contains(required),
            "crate README must describe {required:?}"
        );
    }
}

#[test]
fn design_doc_describes_current_host_handoff_not_stale_store_api() {
    let design = read_repo("docs/design.md");
    for obsolete in [
        "MessageStore",
        "host-implemented trait",
        "render_state",
        "create_card_preview",
        "sample integration snippet",
    ] {
        assert!(
            !design.contains(obsolete),
            "docs/design.md must not teach obsolete wording {obsolete:?}"
        );
    }
    for current in [
        "MessageRecord",
        "FeishuChannel",
        "FeishuSession",
        "docs/host-integration.md",
        "host_flow.rs",
    ] {
        assert!(
            design.contains(current),
            "docs/design.md should point at current host handoff API {current:?}"
        );
    }
}

#[test]
fn adopting_in_cola_section_uses_generic_seams_without_cola_code_or_paths() {
    let guide = read_repo("docs/host-integration.md");
    let heading = "## Adopting in cola";
    let start = guide
        .find(heading)
        .expect("guide must have an Adopting in cola section");
    let section = &guide[start + heading.len()..];
    let end = section
        .find("\n## ")
        .map(|offset| start + heading.len() + offset)
        .unwrap_or(guide.len());
    let adopting = &guide[start..end];

    assert!(
        adopting.matches("- [ ]").count() >= 5,
        "Adopting in cola must be a checklist"
    );
    for forbidden in ["```", "src/", "crates/", ".rs", "Cargo.toml", "cola/"] {
        assert!(
            !adopting.contains(forbidden),
            "Adopting in cola must stay generic and must not contain {forbidden:?}"
        );
    }
}

#[test]
fn host_flow_example_is_declared_test_enabled_without_harness() {
    let manifest = read_repo("crates/crabui-channel-feishu/Cargo.toml");
    assert!(manifest.contains("[[example]]"));
    assert!(manifest.contains("name = \"host_flow\""));
    assert!(manifest.contains("path = \"examples/host_flow.rs\""));
    assert!(manifest.contains("test = true"));
    assert!(manifest.contains("harness = false"));
    let example = read_repo("crates/crabui-channel-feishu/examples/host_flow.rs");
    assert!(example.contains("fn main()"));
    assert!(example.contains("validate_feishu"));
}
