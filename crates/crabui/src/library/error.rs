//! Specification parsing and validation errors.

use std::fmt;

/// One specification error with a stable open string code, a JSON Pointer
/// path, and a deterministic English message.
///
/// Codes currently emitted by [`crate::library`] are `invalid-json`,
/// `invalid-shape`, `invalid-name`, `reserved-name`, `required-after-optional`,
/// `missing-component`, and `invalid-schema`.
#[derive(Clone, PartialEq, Eq)]
pub struct SpecError {
    code: &'static str,
    path: String,
    message: String,
}

impl SpecError {
    pub(crate) fn new(code: &'static str, path: String, message: String) -> Self {
        Self {
            code,
            path,
            message,
        }
    }

    /// Stable error code string, for example `invalid-schema`.
    pub fn code(&self) -> &str {
        self.code
    }

    /// JSON Pointer path to the offending value. The root value has an empty
    /// path (`""`), and `~`/`/` in segments are escaped as `~0`/`~1`.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Deterministic English description of the issue.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for SpecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(formatter, "{}: {}", self.code, self.message)
        } else {
            write!(
                formatter,
                "{} at {}: {}",
                self.code, self.path, self.message
            )
        }
    }
}

impl fmt::Debug for SpecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SpecError")
            .field("code", &self.code)
            .field("path", &self.path)
            .field("message", &self.message)
            .finish()
    }
}

impl std::error::Error for SpecError {}

/// An ordered collection of specification errors.
///
/// Deserialization stops at the first syntax or shape error; semantic
/// validation collects every issue it finds in deterministic source/schema
/// order.
#[derive(Clone, PartialEq, Eq)]
pub struct SpecErrors {
    errors: Vec<SpecError>,
}

impl SpecErrors {
    pub(crate) fn single(error: SpecError) -> Self {
        Self {
            errors: vec![error],
        }
    }

    pub(crate) fn from_vec(errors: Vec<SpecError>) -> Self {
        Self { errors }
    }

    /// Iterates over the errors in report order.
    pub fn iter(&self) -> std::slice::Iter<'_, SpecError> {
        self.errors.iter()
    }

    /// Number of reported errors.
    pub fn len(&self) -> usize {
        self.errors.len()
    }

    /// Returns `true` when no errors were reported.
    pub fn is_empty(&self) -> bool {
        self.errors.is_empty()
    }

    /// Consumes the wrapper and returns the errors in report order.
    pub fn into_errors(self) -> Vec<SpecError> {
        self.errors
    }
}

impl IntoIterator for SpecErrors {
    type Item = SpecError;
    type IntoIter = std::vec::IntoIter<SpecError>;

    fn into_iter(self) -> Self::IntoIter {
        self.errors.into_iter()
    }
}

impl<'a> IntoIterator for &'a SpecErrors {
    type Item = &'a SpecError;
    type IntoIter = std::slice::Iter<'a, SpecError>;

    fn into_iter(self) -> Self::IntoIter {
        self.errors.iter()
    }
}

impl fmt::Display for SpecErrors {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, error) in self.errors.iter().enumerate() {
            if index > 0 {
                formatter.write_str("\n")?;
            }
            write!(formatter, "{error}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for SpecErrors {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("SpecErrors")
            .field(&self.errors)
            .finish()
    }
}

impl std::error::Error for SpecErrors {}
