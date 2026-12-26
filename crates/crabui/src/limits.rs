//! Shared safety limits for untrusted program input and evaluation work.
//!
//! [`Limits`] is the single host-configurable configuration type shared by
//! parsing, streaming, and runtime evaluation. A value of `0` disables the
//! corresponding limit. Enforcement semantics live with the parser and
//! runtime that consume this configuration.

/// Safety limits applied to untrusted OpenUI programs.
///
/// Defaults follow ADR 0007: 256 KiB of source, 4,096 statements, nesting
/// depth 64, 100,000 evaluation steps per revision, and 1,024 bytes per regex
/// pattern. Setting any field to `0` disables that limit.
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

    /// Maximum nesting depth when parsing (`0` disables the limit).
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
