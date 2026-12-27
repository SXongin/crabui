#![no_main]

use crabui_channel_feishu::{validate_feishu, FeishuCard};
use libfuzzer_sys::fuzz_target;
use serde_json::Value;

const MAX_INPUT_BYTES: usize = 64 * 1024;

fuzz_target!(|data: &[u8]| {
    let bounded = &data[..data.len().min(MAX_INPUT_BYTES)];
    let Ok(value) = serde_json::from_slice::<Value>(bounded) else {
        return;
    };

    let first_card = FeishuCard::from_json(value.clone());
    let second_card = FeishuCard::from_json(value);
    let first = validate_feishu(&first_card);
    let second = validate_feishu(&second_card);
    assert_eq!(first, second, "validator must be deterministic");
    assert_eq!(first_card.fallback_text(), second_card.fallback_text());
    assert!(!first_card.fallback_text().is_empty());
    assert!(first_card.fallback_text().chars().count() <= 200);
    assert!(serde_json::to_string(&first_card).is_ok());
});
