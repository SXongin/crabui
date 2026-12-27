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

    #[test]
    fn configured_nesting_limits_above_ceiling_stay_bounded_and_total(
        configured in prop_oneof![
            Just(129usize),
            Just(1_000usize),
            Just(10_000usize),
            Just(usize::MAX),
        ],
        depth in 129usize..=260usize,
        grouped in any::<bool>(),
    ) {
        let library = load_validated_library();
        let (open, close) = if grouped { ("(", ")") } else { ("[", "]") };
        let source = format!(
            "root = Text(\"ok\")\ndeep = {}1{}\n",
            open.repeat(depth),
            close.repeat(depth)
        );
        let limits = Limits::default().with_max_nesting_depth(configured);
        let snapshot = parse_with(&source, &library, &limits);
        let repeated = parse_with(&source, &library, &limits);
        prop_assert_eq!(&snapshot, &repeated);
        prop_assert_eq!(snapshot.statements().len(), 1);
        prop_assert!(snapshot.evaluated_tree().root().is_some());
        let diagnostic = snapshot
            .diagnostics()
            .iter()
            .find(|diagnostic| diagnostic.code() == "limit-exceeded");
        prop_assert!(diagnostic.is_some());
        let diagnostic = diagnostic.unwrap();
        prop_assert_eq!(diagnostic.statement_id(), Some("deep"));
        prop_assert!(diagnostic.message().contains("stack-safety ceiling of 128"));
        prop_assert!(!diagnostic.message().contains(&configured.to_string()));
        prop_assert!(
            snapshot
                .diagnostics()
                .iter()
                .all(|diagnostic| diagnostic.code() != "parse-exception")
        );
    }
}
