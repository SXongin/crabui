//! Deterministic property tests for public parser invariants.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::Limits;
use crabui::parser::{parse, parse_with};
use proptest::prelude::*;

proptest! {
    #[test]
    fn arbitrary_utf8_input_never_panics_and_keeps_utf8_spans(source in any::<String>()) {
        let library = load_validated_library();
        let snapshot = parse(&source, &library);
        for statement in snapshot.statements() {
            let span = statement.span();
            prop_assert!(span.start() <= span.end());
            prop_assert!(span.end() <= source.len());
            prop_assert!(source.is_char_boundary(span.start()));
            prop_assert!(source.is_char_boundary(span.end()));
        }
        let repeated = parse(&source, &library);
        prop_assert_eq!(&snapshot, &repeated);
    }

    #[test]
    fn arbitrary_utf8_input_respects_zero_and_small_limits(source in any::<String>()) {
        let library = load_validated_library();

        let unlimited = parse_with(
            &source,
            &library,
            &Limits::default()
                .with_max_source_bytes(0)
                .with_max_statements(0)
                .with_max_nesting_depth(0),
        );
        prop_assert!(unlimited.statements().len() <= source.len().saturating_add(1));

        let small = parse_with(
            &source,
            &library,
            &Limits::default()
                .with_max_source_bytes(source.len())
                .with_max_statements(2)
                .with_max_nesting_depth(2),
        );
        prop_assert!(small.statements().len() <= 2);
    }
}
