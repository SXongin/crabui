//! Process-boundary tests for the `prompt` command.

mod common;

use common::crabui;
use crabui::PromptOptions;
use crabui_channel_feishu::feishu_system_prompt;

#[test]
fn default_prompt_prints_feishu_system_prompt_to_stdout() {
    let output = crabui(&["prompt"]);

    assert_eq!(output.status.code(), Some(0));
    assert!(
        output.stderr.is_empty(),
        "stderr was: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected = feishu_system_prompt(&PromptOptions::default());
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    assert!(
        expected.contains("Write every statement on its own top-level line"),
        "expected Feishu rules in prompt:\n{expected}"
    );
}
