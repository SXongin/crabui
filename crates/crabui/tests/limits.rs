//! Public-API tests for `crabui::limits::Limits`.

use crabui::limits::Limits;

#[test]
fn limits_defaults_match_adr_0007_values() {
    let limits = Limits::default();
    assert_eq!(limits.max_source_bytes(), 262_144);
    assert_eq!(limits.max_statements(), 4_096);
    assert_eq!(limits.max_nesting_depth(), 64);
    assert_eq!(limits.max_eval_steps(), 100_000);
    assert_eq!(limits.max_regex_pattern_bytes(), 1_024);
}

#[test]
fn limits_builders_set_each_field_independently() {
    let defaults = Limits::default();

    let source = defaults.clone().with_max_source_bytes(1_024);
    assert_eq!(source.max_source_bytes(), 1_024);
    assert_eq!(source.max_statements(), defaults.max_statements());
    assert_eq!(source.max_nesting_depth(), defaults.max_nesting_depth());
    assert_eq!(source.max_eval_steps(), defaults.max_eval_steps());
    assert_eq!(
        source.max_regex_pattern_bytes(),
        defaults.max_regex_pattern_bytes()
    );

    let statements = defaults.clone().with_max_statements(32);
    assert_eq!(statements.max_source_bytes(), defaults.max_source_bytes());
    assert_eq!(statements.max_statements(), 32);

    let nesting = defaults.clone().with_max_nesting_depth(8);
    assert_eq!(nesting.max_nesting_depth(), 8);
    assert_eq!(nesting.max_statements(), defaults.max_statements());

    let steps = defaults.clone().with_max_eval_steps(500);
    assert_eq!(steps.max_eval_steps(), 500);
    assert_eq!(steps.max_nesting_depth(), defaults.max_nesting_depth());

    let regex = defaults.clone().with_max_regex_pattern_bytes(64);
    assert_eq!(regex.max_regex_pattern_bytes(), 64);
    assert_eq!(regex.max_eval_steps(), defaults.max_eval_steps());

    // Consuming builders chain and preserve the remaining defaults.
    let chained = Limits::default()
        .with_max_source_bytes(2_048)
        .with_max_statements(16)
        .with_max_nesting_depth(12)
        .with_max_eval_steps(2_500)
        .with_max_regex_pattern_bytes(128);
    assert_eq!(chained.max_source_bytes(), 2_048);
    assert_eq!(chained.max_statements(), 16);
    assert_eq!(chained.max_nesting_depth(), 12);
    assert_eq!(chained.max_eval_steps(), 2_500);
    assert_eq!(chained.max_regex_pattern_bytes(), 128);
}

#[test]
fn limits_accept_zero_to_disable_each_limit() {
    let disabled = Limits::default()
        .with_max_source_bytes(0)
        .with_max_statements(0)
        .with_max_nesting_depth(0)
        .with_max_eval_steps(0)
        .with_max_regex_pattern_bytes(0);
    assert_eq!(disabled.max_source_bytes(), 0);
    assert_eq!(disabled.max_statements(), 0);
    assert_eq!(disabled.max_nesting_depth(), 0);
    assert_eq!(disabled.max_eval_steps(), 0);
    assert_eq!(disabled.max_regex_pattern_bytes(), 0);
}

#[test]
fn limits_support_clone_debug_and_equality() {
    let configured = Limits::default().with_max_statements(10);
    let cloned = configured.clone();
    assert_eq!(configured, cloned);
    assert_ne!(configured, Limits::default());
    assert!(format!("{configured:?}").contains("Limits"));
}
