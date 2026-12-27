#![no_main]

use std::sync::OnceLock;

use crabui_channel_feishu::{
    decode_card_action, FeishuChannel, FeishuConfig, FormSpec, MessageRecord,
};
use libfuzzer_sys::fuzz_target;
use serde_json::Value;

const MAX_INPUT_BYTES: usize = 64 * 1024;

fn forms() -> &'static [FormSpec] {
    static FORMS: OnceLock<Vec<FormSpec>> = OnceLock::new();
    FORMS
        .get_or_init(|| {
            let channel =
                FeishuChannel::new(FeishuConfig::default()).expect("Feishu channel constructs");
            let source = r#"$title = ""
$points = 3
$team = "core"
$due = ""
root = Root([frm])
frm = Form("New task", "Create", [TextInput("Title", $title), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")]), DatePicker("Due", $due)])
"#;
            channel
                .open_ready(&MessageRecord::new(source))
                .1
                .forms
        })
        .as_slice()
}

fuzz_target!(|data: &[u8]| {
    let bounded = &data[..data.len().min(MAX_INPUT_BYTES)];
    let Ok(value) = serde_json::from_slice::<Value>(bounded) else {
        return;
    };

    let first = decode_card_action(&value, forms());
    let second = decode_card_action(&value, forms());
    assert_eq!(first, second, "decoder must be deterministic");
    if let Err(error) = first {
        assert!(!error.code().is_empty());
        assert!(!error.message().is_empty());
    }

    let unmatched_first = decode_card_action(&value, &[]);
    let unmatched_second = decode_card_action(&value, &[]);
    assert_eq!(unmatched_first, unmatched_second);
});
