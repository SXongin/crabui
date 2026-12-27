//! Shared safety limits for untrusted program input and evaluation work.
//!
//! [`Limits`] is the single host-configurable configuration type shared by
//! parsing, streaming, and runtime evaluation. A value of `0` disables the
//! corresponding configured limit. The parser and evaluator still enforce an
//! inherent fixed stack-safety ceiling for nesting and recursion even when
//! `max_nesting_depth` is `0` or configured above that ceiling (ADR 0007
//! amendment); configured values above the ceiling are clamped to it, and
//! violating the ceiling reports a non-fatal `limit-exceeded` with the
//! effective enforced bound. Enforcement semantics live with the parser and
//! runtime that consume this configuration.

/// Safety limits applied to untrusted OpenUI programs.
///
/// Defaults follow ADR 0007: 256 KiB of source, 4,096 statements, nesting
/// depth 64, 100,000 evaluation steps per revision, and 1,024 bytes per regex
/// pattern. Setting any field to `0` disables that configured limit; nesting
/// and evaluator traversal still have the inherent stack-safety ceiling
/// described in the ADR 0007 amendment, which also caps configured nesting
/// limits above it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    max_source_bytes: usize,
    max_statements: usize,
    max_nesting_depth: usize,
    max_eval_steps: usize,
    max_regex_pattern_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_source_bytes: 262_144,
            max_statements: 4_096,
            max_nesting_depth: 64,
            max_eval_steps: 100_000,
            max_regex_pattern_bytes: 1_024,
        }
    }
}

impl Limits {
    /// Maximum source size in UTF-8 bytes (`0` disables the limit).
    pub fn max_source_bytes(&self) -> usize {
        self.max_source_bytes
    }

    /// Maximum number of statements in a program (`0` disables the limit).
    pub fn max_statements(&self) -> usize {
        self.max_statements
    }

    /// Maximum nesting depth when parsing (`0` disables the configured limit;
    /// the inherent stack-safety ceiling still applies and caps larger values).
    pub fn max_nesting_depth(&self) -> usize {
        self.max_nesting_depth
    }

    /// Maximum evaluation steps per revision (`0` disables the limit).
    pub fn max_eval_steps(&self) -> usize {
        self.max_eval_steps
    }

    /// Maximum regex-pattern size in bytes (`0` disables the limit).
    pub fn max_regex_pattern_bytes(&self) -> usize {
        self.max_regex_pattern_bytes
    }

    /// Returns a copy configured with a new maximum source size in bytes.
    #[must_use]
    pub fn with_max_source_bytes(mut self, max_source_bytes: usize) -> Self {
        self.max_source_bytes = max_source_bytes;
        self
    }

    /// Returns a copy configured with a new maximum statement count.
    #[must_use]
    pub fn with_max_statements(mut self, max_statements: usize) -> Self {
        self.max_statements = max_statements;
        self
    }

    /// Returns a copy configured with a new maximum nesting depth.
    ///
    /// Setting the depth to `0` disables the configured limit; the inherent
    /// stack-safety ceiling still applies and caps larger values.
    #[must_use]
    pub fn with_max_nesting_depth(mut self, max_nesting_depth: usize) -> Self {
        self.max_nesting_depth = max_nesting_depth;
        self
    }

    /// Returns a copy configured with a new maximum evaluation-step count.
    #[must_use]
    pub fn with_max_eval_steps(mut self, max_eval_steps: usize) -> Self {
        self.max_eval_steps = max_eval_steps;
        self
    }

    /// Returns a copy configured with a new maximum regex-pattern size.
    #[must_use]
    pub fn with_max_regex_pattern_bytes(mut self, max_regex_pattern_bytes: usize) -> Self {
        self.max_regex_pattern_bytes = max_regex_pattern_bytes;
        self
    }
}
