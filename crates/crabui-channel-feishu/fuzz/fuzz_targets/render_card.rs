#![no_main]

use std::sync::OnceLock;

use crabui_channel_feishu::{FeishuChannel, FeishuConfig, MessageRecord};
use libfuzzer_sys::fuzz_target;

const MAX_INPUT_BYTES: usize = 16 * 1024;

fn channel() -> &'static FeishuChannel {
    static CHANNEL: OnceLock<FeishuChannel> = OnceLock::new();
    CHANNEL.get_or_init(|| {
        FeishuChannel::new(FeishuConfig::default()).expect("Feishu channel constructs")
    })
}

fuzz_target!(|data: &[u8]| {
    let bounded = &data[..data.len().min(MAX_INPUT_BYTES)];
    let source = String::from_utf8_lossy(bounded);
    let source = source.as_ref();

    let (_, left) = channel().open_ready(&MessageRecord::new(source));
    let (_, right) = channel().open_ready(&MessageRecord::new(source));
    assert_eq!(left.card.as_json(), right.card.as_json());
    assert_eq!(left.record, right.record);
    assert_eq!(left.effects, right.effects);
    assert_eq!(left.events, right.events);
    assert_eq!(left.diagnostics, right.diagnostics);
    if left
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code() == "render-error")
    {
        assert_eq!(left.card.fallback_text(), "…");
    }

    let (mut stream_left, _) = channel().open_streaming();
    let (mut stream_right, _) = channel().open_streaming();
    let mut boundaries = source
        .char_indices()
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    boundaries.push(source.len());
    let cut = boundaries[boundaries.len() / 2];
    let (head, tail) = source.split_at(cut);
    for chunk in [head, tail] {
        let left = stream_left.push_source(chunk);
        let right = stream_right.push_source(chunk);
        assert_eq!(left.card.as_json(), right.card.as_json());
        assert!(left.effects.is_empty());
        assert!(left.events.is_empty());
        assert!(right.effects.is_empty());
        assert!(right.events.is_empty());
    }
    let finished_left = stream_left.finish_source();
    let finished_right = stream_right.finish_source();
    assert_eq!(finished_left.card.as_json(), finished_right.card.as_json());
    assert_eq!(finished_left.record, finished_right.record);
});
