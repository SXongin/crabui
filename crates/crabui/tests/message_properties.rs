//! Property tests for the tolerant OpenUI 1.0 message protocol.

use crabui::message::{Message, build_message, parse_message};
use proptest::prelude::*;

fn marker_safe_string() -> impl Strategy<Value = String> {
    any::<String>().prop_filter("marker-safe content/context", |value| {
        !value.contains("]]>openui:") && !value.ends_with('\r')
    })
}

proptest! {
    #[test]
    fn parse_message_never_panics_and_is_deterministic(input in any::<String>()) {
        let first = parse_message(&input);
        let second = parse_message(&input);
        prop_assert_eq!(first, second);
    }

    #[test]
    fn build_message_never_panics_and_is_deterministic(
        content in any::<String>(),
        context in prop::option::of(any::<String>()),
        attributes in prop::collection::vec((any::<String>(), any::<String>()), 0..6),
        ended in any::<bool>(),
    ) {
        let message = Message {
            content,
            context,
            attributes,
            ended,
        };
        let first = build_message(&message);
        let second = build_message(&message);
        prop_assert_eq!(&first, &second);
        let parsed = parse_message(&first);
        prop_assert_eq!(parse_message(&first), parsed);
    }

    #[test]
    fn build_then_parse_recovers_marker_safe_messages(
        content in marker_safe_string(),
        context in prop::option::of(marker_safe_string()),
        attributes in prop::collection::vec((any::<String>(), any::<String>()), 0..6),
        ended in any::<bool>(),
    ) {
        let message = Message {
            content,
            context,
            attributes,
            ended,
        };
        let built = build_message(&message);
        let parsed = parse_message(&built);
        prop_assert_eq!(parsed, message);
    }
}
