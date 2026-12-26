//! Public-API tests for `crabui::diagnostics`.

use crabui::diagnostics::{Diagnostic, DiagnosticSeverity, DiagnosticSource, Span, codes};
use serde_json::{Value, json};

#[test]
fn diagnostic_serializes_minimal_wire_object_with_exact_key_order() {
    let diagnostic = Diagnostic::new(
        DiagnosticSource::Parser,
        "parse-failed",
        "the response has no statements",
    );

    assert_eq!(diagnostic.source(), DiagnosticSource::Parser);
    assert_eq!(diagnostic.code(), "parse-failed");
    assert_eq!(diagnostic.message(), "the response has no statements");
    assert_eq!(diagnostic.statement_id(), None);
    assert_eq!(diagnostic.component(), None);
    assert_eq!(diagnostic.path(), None);
    assert_eq!(diagnostic.hint(), None);
    assert_eq!(diagnostic.tool_name(), None);
    assert_eq!(diagnostic.severity(), None);
    assert_eq!(diagnostic.span(), None);

    assert_eq!(
        serde_json::to_string(&diagnostic).expect("serialize diagnostic"),
        r#"{"source":"parser","code":"parse-failed","message":"the response has no statements"}"#
    );
}

#[test]
fn diagnostic_sources_serialize_as_lowercase_strings() {
    assert_eq!(
        serde_json::to_value(DiagnosticSource::Parser).expect("serialize parser"),
        json!("parser")
    );
    assert_eq!(
        serde_json::to_value(DiagnosticSource::Runtime).expect("serialize runtime"),
        json!("runtime")
    );
    assert_eq!(
        serde_json::to_value(DiagnosticSource::Query).expect("serialize query"),
        json!("query")
    );
    assert_eq!(
        serde_json::to_value(DiagnosticSource::Mutation).expect("serialize mutation"),
        json!("mutation")
    );
}

#[test]
fn diagnostic_builders_populate_optional_fields_and_exclude_span_from_json() {
    let span = Span::new(10, 42);
    assert_eq!(span.start, 10);
    assert_eq!(span.end, 42);
    assert_eq!(span.start(), 10);
    assert_eq!(span.end(), 42);
    assert_eq!(Span::new(0, 0), Span { start: 0, end: 0 });

    let diagnostic = Diagnostic::new(
        DiagnosticSource::Parser,
        "missing-required",
        "missing required field \"/labels\"",
    )
    .with_statement_id("chart")
    .with_component("BarChart")
    .with_path("/labels")
    .with_hint("Signature: BarChart(labels*, series*, variant). * marks required")
    .with_span(span);

    assert_eq!(diagnostic.source(), DiagnosticSource::Parser);
    assert_eq!(diagnostic.code(), "missing-required");
    assert_eq!(diagnostic.statement_id(), Some("chart"));
    assert_eq!(diagnostic.component(), Some("BarChart"));
    assert_eq!(diagnostic.path(), Some("/labels"));
    assert_eq!(diagnostic.message(), "missing required field \"/labels\"");
    assert_eq!(
        diagnostic.hint(),
        Some("Signature: BarChart(labels*, series*, variant). * marks required")
    );
    assert_eq!(diagnostic.tool_name(), None);
    assert_eq!(diagnostic.severity(), None);
    assert_eq!(diagnostic.span(), Some(span));

    assert_eq!(
        serde_json::to_string(&diagnostic).expect("serialize diagnostic"),
        concat!(
            r#"{"source":"parser","code":"missing-required","statementId":"chart","#,
            r#""component":"BarChart","path":"/labels","#,
            r#""message":"missing required field \"/labels\"","#,
            r#""hint":"Signature: BarChart(labels*, series*, variant). * marks required"}"#
        )
    );
}

#[test]
fn diagnostic_query_tool_name_and_warning_severity_serialize_in_spec_order() {
    let tool = Diagnostic::new(
        DiagnosticSource::Query,
        "tool-not-found",
        "unknown tool \"search\"",
    )
    .with_tool_name("search");
    assert_eq!(tool.tool_name(), Some("search"));
    assert_eq!(
        serde_json::to_string(&tool).expect("serialize tool diagnostic"),
        concat!(
            r#"{"source":"query","code":"tool-not-found","#,
            r#""message":"unknown tool \"search\"","toolName":"search"}"#
        )
    );

    let warning = Diagnostic::new(
        DiagnosticSource::Runtime,
        "no-root",
        "no root statement found",
    )
    .with_warning();
    assert_eq!(warning.severity(), Some(DiagnosticSeverity::Warning));
    assert_eq!(
        serde_json::to_string(&warning).expect("serialize warning diagnostic"),
        concat!(
            r#"{"source":"runtime","code":"no-root","#,
            r#""message":"no root statement found","severity":"warning"}"#
        )
    );

    assert_eq!(
        serde_json::to_string(&DiagnosticSeverity::Warning).expect("serialize severity"),
        r#""warning""#
    );
}

#[test]
fn warning_severity_is_ignored_for_every_non_no_root_code() {
    let fatal_codes = [
        codes::UNKNOWN_COMPONENT,
        codes::MISSING_REQUIRED,
        codes::NULL_REQUIRED,
        codes::TYPE_MISMATCH,
        codes::EXCESS_ARGS,
        codes::INLINE_RESERVED,
        codes::UNKNOWN_FUNCTION,
        codes::PARSE_FAILED,
        codes::PARSE_EXCEPTION,
        codes::RUNTIME_ERROR,
        codes::RENDER_ERROR,
        codes::TOOL_NOT_FOUND,
        codes::TOOL_ERROR,
        codes::MCP_ERROR,
        codes::LIMIT_EXCEEDED,
        codes::VALIDATION_FAILED,
        "channel-specific",
    ];

    for code in fatal_codes {
        let diagnostic =
            Diagnostic::new(DiagnosticSource::Runtime, code, "a fatal failure").with_warning();
        assert_eq!(diagnostic.severity(), None, "code {code}");
        let value = serde_json::to_value(&diagnostic).expect("serialize diagnostic");
        let object = value.as_object().expect("wire error object");
        assert!(!object.contains_key("severity"), "code {code}");
        assert_eq!(
            object.get("severity"),
            None,
            "warning must never be emitted for code {code}"
        );
    }

    let generic_severity = Diagnostic::new(
        DiagnosticSource::Runtime,
        codes::TYPE_MISMATCH,
        "a fatal failure",
    )
    .with_severity(DiagnosticSeverity::Warning);
    assert_eq!(generic_severity.severity(), None);
    assert_eq!(
        serde_json::to_value(&generic_severity)
            .expect("serialize diagnostic")
            .get("severity"),
        None
    );
}

#[test]
fn only_explicitly_warned_no_root_reports_warning_severity() {
    let fatal_no_root = Diagnostic::new(
        DiagnosticSource::Runtime,
        codes::NO_ROOT,
        "no root statement found",
    );
    assert_eq!(fatal_no_root.severity(), None);
    assert_eq!(
        serde_json::to_string(&fatal_no_root).expect("serialize fatal no-root"),
        r#"{"source":"runtime","code":"no-root","message":"no root statement found"}"#
    );

    let non_fatal_no_root = fatal_no_root.with_warning();
    assert_eq!(
        non_fatal_no_root.severity(),
        Some(DiagnosticSeverity::Warning)
    );
    let value: Value =
        serde_json::to_value(&non_fatal_no_root).expect("serialize non-fatal no-root");
    assert_eq!(
        value.get("severity"),
        Some(&Value::String("warning".to_owned()))
    );
}

#[test]
fn code_catalog_exposes_all_language_and_extension_codes() {
    let expected = [
        (codes::UNKNOWN_COMPONENT, "unknown-component"),
        (codes::MISSING_REQUIRED, "missing-required"),
        (codes::NULL_REQUIRED, "null-required"),
        (codes::TYPE_MISMATCH, "type-mismatch"),
        (codes::EXCESS_ARGS, "excess-args"),
        (codes::INLINE_RESERVED, "inline-reserved"),
        (codes::UNKNOWN_FUNCTION, "unknown-function"),
        (codes::NO_ROOT, "no-root"),
        (codes::PARSE_FAILED, "parse-failed"),
        (codes::PARSE_EXCEPTION, "parse-exception"),
        (codes::RUNTIME_ERROR, "runtime-error"),
        (codes::RENDER_ERROR, "render-error"),
        (codes::TOOL_NOT_FOUND, "tool-not-found"),
        (codes::TOOL_ERROR, "tool-error"),
        (codes::MCP_ERROR, "mcp-error"),
        (codes::LIMIT_EXCEEDED, "limit-exceeded"),
        (codes::VALIDATION_FAILED, "validation-failed"),
    ];
    assert_eq!(expected.len(), 17);
    for (actual, wire) in expected {
        assert_eq!(actual, wire);
    }

    // Codes are open strings: callers may supply their own.
    let custom = Diagnostic::new(
        DiagnosticSource::Runtime,
        "channel-specific",
        "custom failure",
    );
    assert_eq!(custom.code(), "channel-specific");
}
