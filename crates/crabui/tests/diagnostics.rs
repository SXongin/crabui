//! Public-API tests for `crabui::diagnostics`.

use crabui::diagnostics::{Diagnostic, DiagnosticSource};
use serde_json::json;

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
