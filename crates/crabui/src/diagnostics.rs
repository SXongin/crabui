//! Structured diagnostics for OpenUI parsing, evaluation, and queries.
//!
//! A [`Diagnostic`] is an opaque data value carrying the OpenUI 1.0 error
//! shape and stable string codes. It is serialized directly to the
//! `language.md` §8.3 wire error object.

use serde::Serialize;

/// The pipeline stage that produced a [`Diagnostic`].
///
/// Sources serialize as lowercase strings (`"parser"`, `"runtime"`, `"query"`,
/// `"mutation"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSource {
    /// Parsing and statement/component validation.
    Parser,
    /// Expression evaluation and rendering during a runtime revision.
    Runtime,
    /// A host query call.
    Query,
    /// A host mutation call.
    Mutation,
}

/// Non-fatal severity carried by a [`Diagnostic`].
///
/// The wire format emits `"severity":"warning"` only for non-fatal
/// diagnostics, today only the `no-root` warning; fatal diagnostics leave the
/// severity absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSeverity {
    /// The diagnostic is a non-fatal warning and the page still renders.
    Warning,
}

/// A UTF-8 byte range into a source program.
///
/// Spans are Rust-side metadata for editors and diagnostics ordering; they are
/// never included in the serialized OpenUI wire error object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    /// Byte offset of the first byte in the range.
    pub start: usize,
    /// Byte offset one past the last byte in the range.
    pub end: usize,
}

impl Span {
    /// Creates a span from a start byte offset and an end byte offset.
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// Byte offset of the first byte in the range.
    pub fn start(&self) -> usize {
        self.start
    }

    /// Byte offset one past the last byte in the range.
    pub fn end(&self) -> usize {
        self.end
    }
}

/// Opaque diagnostic value in the OpenUI 1.0 error-object shape.
///
/// Construct diagnostics with [`Diagnostic::new`] and chain the consuming
/// builders for optional location, hint, tool, span, and severity metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    source: DiagnosticSource,
    code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    statement_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    component: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    severity: Option<DiagnosticSeverity>,
    #[serde(skip)]
    span: Option<Span>,
}

impl Diagnostic {
    /// Creates a diagnostic from its source stage, stable string code, and
    /// deterministic English message.
    pub fn new(
        source: DiagnosticSource,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            source,
            code: code.into(),
            statement_id: None,
            component: None,
            path: None,
            message: message.into(),
            hint: None,
            tool_name: None,
            severity: None,
            span: None,
        }
    }

    /// Attaches the statement identifier this diagnostic points at.
    #[must_use]
    pub fn with_statement_id(mut self, statement_id: impl Into<String>) -> Self {
        self.statement_id = Some(statement_id.into());
        self
    }

    /// Attaches the component name associated with this diagnostic.
    #[must_use]
    pub fn with_component(mut self, component: impl Into<String>) -> Self {
        self.component = Some(component.into());
        self
    }

    /// Attaches a prop or JSON Pointer path inside the offending value.
    #[must_use]
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Attaches a short signature or available-names hint.
    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Attaches the tool name for a query or mutation diagnostic.
    #[must_use]
    pub fn with_tool_name(mut self, tool_name: impl Into<String>) -> Self {
        self.tool_name = Some(tool_name.into());
        self
    }

    /// Attaches a UTF-8 byte span in the source program.
    ///
    /// Spans are Rust-side metadata and are never serialized.
    #[must_use]
    pub fn with_span(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    /// Marks the diagnostic with the given severity.
    #[must_use]
    pub fn with_severity(mut self, severity: DiagnosticSeverity) -> Self {
        self.severity = Some(severity);
        self
    }

    /// Marks the diagnostic as a non-fatal warning.
    #[must_use]
    pub fn with_warning(self) -> Self {
        self.with_severity(DiagnosticSeverity::Warning)
    }

    /// Pipeline stage that produced this diagnostic.
    pub fn source(&self) -> DiagnosticSource {
        self.source
    }

    /// Stable string error code, for example `unknown-component`.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Statement identifier this diagnostic points at, when known.
    pub fn statement_id(&self) -> Option<&str> {
        self.statement_id.as_deref()
    }

    /// Component name associated with this diagnostic, when known.
    pub fn component(&self) -> Option<&str> {
        self.component.as_deref()
    }

    /// Prop or JSON Pointer path inside the offending value, when known.
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    /// Deterministic English message describing the failure.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Short hint (a signature or available names), when present.
    pub fn hint(&self) -> Option<&str> {
        self.hint.as_deref()
    }

    /// Tool name for query and mutation diagnostics, when known.
    pub fn tool_name(&self) -> Option<&str> {
        self.tool_name.as_deref()
    }

    /// Non-fatal warning severity, when applicable.
    pub fn severity(&self) -> Option<DiagnosticSeverity> {
        self.severity
    }

    /// UTF-8 byte range in the source program, when known.
    ///
    /// Spans are never serialized into the wire error object.
    pub fn span(&self) -> Option<Span> {
        self.span
    }
}
