//! Compiler-style formatting for CrabUI diagnostics and fatal CLI errors.

use std::fmt;

use crabui::Diagnostic;
use crabui::diagnostics::DiagnosticSeverity;

/// Fatal CLI input, library, or output error ready to print to stderr.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CliError {
    code: String,
    location: Option<String>,
    message: String,
    hint: Option<String>,
}

impl CliError {
    /// Creates a fatal CLI error with a stable code and message.
    pub(crate) fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            location: None,
            message: message.into(),
            hint: None,
        }
    }

    /// Attaches the file path, stdin marker, or JSON Pointer location.
    pub(crate) fn with_location(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }

    /// Attaches a short actionable hint.
    pub(crate) fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_block(
            formatter,
            "error",
            &self.code,
            &self.message,
            self.location.as_deref(),
            self.hint.as_deref(),
        )
    }
}

impl std::error::Error for CliError {}

/// Formats a CrabUI diagnostic as a compiler-style stderr block.
///
/// The header carries the level (`error` or `warning`), stable diagnostic
/// code, and message. A location line is included when the diagnostic names a
/// statement, component, path, or tool, and a hint line is included when the
/// diagnostic provides one.
pub fn format_diagnostic(diagnostic: &Diagnostic) -> String {
    let level = if matches!(diagnostic.severity(), Some(DiagnosticSeverity::Warning)) {
        "warning"
    } else {
        "error"
    };
    let location = diagnostic_location(diagnostic);
    let mut output = String::new();
    write_block_into(
        &mut output,
        level,
        diagnostic.code(),
        diagnostic.message(),
        location.as_deref(),
        diagnostic.hint(),
    )
    .expect("writing to a String cannot fail");
    output
}

fn diagnostic_location(diagnostic: &Diagnostic) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(statement_id) = diagnostic.statement_id() {
        parts.push(format!("statement {statement_id}"));
    }
    if let Some(component) = diagnostic.component() {
        parts.push(format!("component {component}"));
    }
    if let Some(path) = diagnostic.path() {
        parts.push(format!("path {path}"));
    }
    if let Some(tool_name) = diagnostic.tool_name() {
        parts.push(format!("tool {tool_name}"));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(", "))
    }
}

fn write_block(
    formatter: &mut fmt::Formatter<'_>,
    level: &str,
    code: &str,
    message: &str,
    location: Option<&str>,
    hint: Option<&str>,
) -> fmt::Result {
    write!(formatter, "{level}[{code}]: {message}")?;
    if let Some(location) = location {
        write!(formatter, "\n  --> {location}")?;
    }
    if let Some(hint) = hint {
        write!(formatter, "\n  hint: {hint}")?;
    }
    Ok(())
}

fn write_block_into(
    output: &mut String,
    level: &str,
    code: &str,
    message: &str,
    location: Option<&str>,
    hint: Option<&str>,
) -> fmt::Result {
    use std::fmt::Write;

    write!(output, "{level}[{code}]: {message}")?;
    if let Some(location) = location {
        write!(output, "\n  --> {location}")?;
    }
    if let Some(hint) = hint {
        write!(output, "\n  hint: {hint}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crabui::diagnostics::codes;
    use crabui::{Diagnostic, DiagnosticSource};

    #[test]
    fn format_diagnostic_includes_code_location_message_and_hint() {
        let diagnostic = Diagnostic::new(
            DiagnosticSource::Parser,
            codes::UNKNOWN_COMPONENT,
            "Unknown component Chart",
        )
        .with_statement_id("root")
        .with_component("Chart")
        .with_path("/children/0")
        .with_hint("Available components: Root, Section");

        assert_eq!(
            format_diagnostic(&diagnostic),
            concat!(
                "error[unknown-component]: Unknown component Chart\n",
                "  --> statement root, component Chart, path /children/0\n",
                "  hint: Available components: Root, Section"
            )
        );
    }

    #[test]
    fn warning_diagnostics_use_warning_level_and_omit_missing_location_and_hint() {
        let diagnostic = Diagnostic::new(
            DiagnosticSource::Parser,
            codes::NO_ROOT,
            "no root statement found",
        )
        .with_warning();

        assert_eq!(
            format_diagnostic(&diagnostic),
            "warning[no-root]: no root statement found"
        );
    }
}
