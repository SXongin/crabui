//! Property tests for `Limits` builders and accessors.

use crabui::limits::Limits;
use proptest::prelude::*;

proptest! {
    #[test]
    fn arbitrary_limit_values_round_trip_deterministically(
        source in any::<usize>(),
        statements in any::<usize>(),
        nesting in any::<usize>(),
        steps in any::<usize>(),
        regex in any::<usize>(),
    ) {
        let build = || {
            Limits::default()
                .with_max_source_bytes(source)
                .with_max_statements(statements)
                .with_max_nesting_depth(nesting)
                .with_max_eval_steps(steps)
                .with_max_regex_pattern_bytes(regex)
        };

        let limits = build();
        prop_assert_eq!(limits.max_source_bytes(), source);
        prop_assert_eq!(limits.max_statements(), statements);
        prop_assert_eq!(limits.max_nesting_depth(), nesting);
        prop_assert_eq!(limits.max_eval_steps(), steps);
        prop_assert_eq!(limits.max_regex_pattern_bytes(), regex);

        let rebuilt = build();
        prop_assert_eq!(&limits, &rebuilt);
        prop_assert_eq!(format!("{limits:?}"), format!("{rebuilt:?}"));
        prop_assert_eq!(limits.clone(), rebuilt);
    }
}
