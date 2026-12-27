//! Deterministic property tests for `merge_statements` invariants and totality.

#[allow(dead_code)]
mod common;

use std::collections::HashSet;

use common::load_validated_library;
use crabui::diagnostics::codes;
use crabui::parser::{merge_statements, parse, parse_with};
use proptest::prelude::*;

fn statement_names(source: &str, library: &crabui::ValidatedLibrary) -> Vec<String> {
    parse(source, library)
        .statements()
        .iter()
        .map(|statement| statement.name().to_owned())
        .collect()
}

proptest! {
    #[test]
    fn arbitrary_utf8_current_and_patch_produce_total_deterministic_results(
        current in any::<String>(),
        patch in any::<String>(),
    ) {
        let library = load_validated_library();
        let result = merge_statements(&current, &patch, &library);
        let repeated = merge_statements(&current, &patch, &library);
        prop_assert_eq!(&result, &repeated);

        let merged = result.merged_source();
        let fatal_limit = merged.is_empty()
            && result.statements().is_empty()
            && result.diagnostics().len() == 1
            && result.diagnostics()[0].code() == codes::LIMIT_EXCEEDED;
        if fatal_limit {
            prop_assert!(merged.is_empty());
            prop_assert!(result.program().statements().is_empty());
            prop_assert!(result.program().evaluated_tree().root().is_none());
        } else {
            let batch = parse_with(merged, &library, &crabui::Limits::default());
            prop_assert_eq!(result.diagnostics(), batch.diagnostics());
            prop_assert_eq!(result.statements(), batch.statements());
            prop_assert_eq!(result.program(), &batch);
        }
        prop_assert!(result.diagnostics().iter().all(|diagnostic| diagnostic.code() != codes::PARSE_EXCEPTION));

        for statement in result.statements() {
            let span = statement.span();
            prop_assert!(span.start() <= span.end());
            prop_assert!(span.end() <= merged.len());
            prop_assert!(merged.is_char_boundary(span.start()));
            prop_assert!(merged.is_char_boundary(span.end()));
        }
    }

    #[test]
    fn merge_invariants_hold_for_generated_programs(
        current in generated_program(),
        patch in generated_program(),
    ) {
        let library = load_validated_library();
        let result = merge_statements(&current, &patch, &library);
        let merged = result.merged_source();

        let names = statement_names(merged, &library);
        let unique: HashSet<&str> = names.iter().map(String::as_str).collect();
        prop_assert!(names.len() == unique.len(), "merged names must be unique: {:?}", names);
        let metadata_names: Vec<String> = result
            .statements()
            .iter()
            .map(|statement| statement.name().to_owned())
            .collect();
        prop_assert_eq!(&metadata_names, &names);

        if unique.contains("root") {
            prop_assert!(
                result.program().orphans().is_empty(),
                "root-present merged program must have no value orphans: {:?}",
                result.program().orphans()
            );
        }
    }
}

fn generated_program() -> impl Strategy<Value = String> {
    let statement = (
        prop_oneof![Just("root"), Just("a"), Just("b"), Just("$s"), Just("q"),],
        prop_oneof![
            Just("null"),
            Just("Text(\"A\")"),
            Just("Text(\"B\")"),
            Just("Stack([a])"),
            Just("Query(\"fetch\", {}, {})"),
            Just("123"),
        ],
    )
        .prop_map(|(name, value)| format!("{name} = {value}"));
    proptest::collection::vec(statement, 0..6).prop_map(|statements| statements.join("\n"))
}
