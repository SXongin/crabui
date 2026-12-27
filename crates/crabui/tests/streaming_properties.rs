//! Deterministic property tests for streaming parser invariants.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::Limits;
use crabui::parser::{StreamParser, parse, parse_with};
use proptest::prelude::*;

proptest! {
    #[test]
    fn arbitrary_chunks_never_panic_and_finish_equals_batch(chunks in proptest::collection::vec(any::<String>(), 0..8)) {
        let library = load_validated_library();
        let source: String = chunks.concat();
        let mut parser = StreamParser::new(&library);
        let mut last = None;
        for chunk in &chunks {
            let _ = parser.push("");
            last = Some(parser.push(chunk));
        }
        let last = last.unwrap_or_else(|| parser.push(""));
        prop_assert_eq!(parser.source(), source.as_str());
        for statement in last.program().statements() {
            let span = statement.span();
            prop_assert!(span.start() <= span.end());
            prop_assert!(span.end() <= source.len());
            prop_assert!(source.is_char_boundary(span.start()));
            prop_assert!(source.is_char_boundary(span.end()));
        }
        let finished = parser.finish();
        let batch = parse(&source, &library);
        prop_assert_eq!(&finished, &batch);
    }

    #[test]
    fn arbitrary_splits_of_known_streams_are_equivalent(
        source in any::<String>(),
        cuts in proptest::collection::vec(any::<usize>(), 0..10),
    ) {
        let library = load_validated_library();
        let full = parse(&source, &library);
        let boundaries: Vec<usize> = source
            .char_indices()
            .map(|(index, _)| index)
            .chain(std::iter::once(source.len()))
            .collect();
        let mut positions: Vec<usize> = cuts
            .iter()
            .map(|cut| boundaries[cut % boundaries.len()])
            .collect();
        positions.sort_unstable();
        let mut parser = StreamParser::new(&library);
        let mut start = 0usize;
        for position in positions {
            if position < start {
                continue;
            }
            let _ = parser.push("");
            let _ = parser.push(&source[start..position]);
            start = position;
        }
        let _ = parser.push(&source[start..]);
        prop_assert_eq!(parser.source(), source.as_str());
        prop_assert_eq!(parser.finish(), full);
    }

    #[test]
    fn arbitrary_chunks_with_small_limits_latch_cleanly(
        chunks in proptest::collection::vec(any::<String>(), 0..6),
        max_statements in 0usize..=2,
        max_source_bytes in 0usize..=32,
    ) {
        let library = load_validated_library();
        let limits = Limits::default()
            .with_max_source_bytes(max_source_bytes)
            .with_max_statements(max_statements);
        let mut parser = StreamParser::with_limits(&library, &limits);
        let mut batch_source = String::new();
        let mut expected_source = String::new();
        let mut latched_source: Option<String> = None;
        let mut source_limit_exceeded = false;
        for chunk in &chunks {
            batch_source.push_str(chunk);
            let exceeds_source_limit = max_source_bytes > 0
                && parser
                    .source()
                    .len()
                    .saturating_add(chunk.len())
                    > max_source_bytes;
            let snapshot = parser.push(chunk);
            if let Some(latched) = &latched_source {
                prop_assert_eq!(parser.source(), latched.as_str());
            } else if exceeds_source_limit {
                prop_assert_eq!(parser.source(), expected_source.as_str());
                prop_assert!(parser.source().len() <= max_source_bytes);
                source_limit_exceeded = true;
                latched_source = Some(parser.source().to_owned());
            } else {
                expected_source.push_str(chunk);
                prop_assert_eq!(parser.source(), expected_source.as_str());
                let fatal_limit = snapshot.program().statements().is_empty()
                    && snapshot
                        .program()
                        .diagnostics()
                        .iter()
                        .any(|diagnostic| diagnostic.code() == "limit-exceeded");
                if fatal_limit {
                    latched_source = Some(parser.source().to_owned());
                }
            }
        }
        let final_source = parser.source().to_owned();
        let finished = parser.finish();
        let batch = if source_limit_exceeded {
            parse_with(&batch_source, &library, &limits)
        } else {
            parse_with(&final_source, &library, &limits)
        };
        prop_assert_eq!(&finished, &batch);
    }
}
