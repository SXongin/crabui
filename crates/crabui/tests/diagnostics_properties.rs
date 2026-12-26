//! Property tests for `Diagnostic` serialization.

use crabui::diagnostics::{Diagnostic, DiagnosticSeverity, DiagnosticSource, Span, codes};
use proptest::prelude::*;
use serde_json::Value;

const CATALOG_CODES: [&str; 17] = [
    codes::UNKNOWN_COMPONENT,
    codes::MISSING_REQUIRED,
    codes::NULL_REQUIRED,
    codes::TYPE_MISMATCH,
    codes::EXCESS_ARGS,
    codes::INLINE_RESERVED,
    codes::UNKNOWN_FUNCTION,
    codes::NO_ROOT,
    codes::PARSE_FAILED,
    codes::PARSE_EXCEPTION,
    codes::RUNTIME_ERROR,
    codes::RENDER_ERROR,
    codes::TOOL_NOT_FOUND,
    codes::TOOL_ERROR,
    codes::MCP_ERROR,
    codes::LIMIT_EXCEEDED,
    codes::VALIDATION_FAILED,
];

fn code_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        prop::sample::select(CATALOG_CODES.as_slice()).prop_map(str::to_owned),
        Just(codes::NO_ROOT.to_owned()),
    ]
}

fn diagnostic_source_strategy() -> impl Strategy<Value = DiagnosticSource> {
    prop_oneof![
        Just(DiagnosticSource::Parser),
        Just(DiagnosticSource::Runtime),
        Just(DiagnosticSource::Query),
        Just(DiagnosticSource::Mutation),
    ]
}

fn diagnostic_source_wire(source: DiagnosticSource) -> &'static str {
    match source {
        DiagnosticSource::Parser => "parser",
        DiagnosticSource::Runtime => "runtime",
        DiagnosticSource::Query => "query",
        DiagnosticSource::Mutation => "mutation",
    }
}

#[derive(Debug, Clone)]
struct DiagnosticData {
    source: DiagnosticSource,
    code: String,
    message: String,
    statement_id: Option<String>,
    component: Option<String>,
    path: Option<String>,
    hint: Option<String>,
    tool_name: Option<String>,
    warning: bool,
    span: Option<Span>,
}

fn diagnostic_strategy() -> impl Strategy<Value = DiagnosticData> {
    (
        diagnostic_source_strategy(),
        code_strategy(),
        any::<String>(),
        prop::option::of(any::<String>()),
        prop::option::of(any::<String>()),
        prop::option::of(any::<String>()),
        prop::option::of(any::<String>()),
        prop::option::of(any::<String>()),
        any::<bool>(),
        prop::option::of(
            (any::<usize>(), any::<usize>()).prop_map(|(start, end)| Span::new(start, end)),
        ),
    )
        .prop_map(
            |(
                source,
                code,
                message,
                statement_id,
                component,
                path,
                hint,
                tool_name,
                warning,
                span,
            )| DiagnosticData {
                source,
                code,
                message,
                statement_id,
                component,
                path,
                hint,
                tool_name,
                warning,
                span,
            },
        )
}

fn build(data: &DiagnosticData) -> Diagnostic {
    let mut diagnostic = Diagnostic::new(data.source, data.code.as_str(), data.message.as_str());
    if let Some(statement_id) = data.statement_id.as_deref() {
        diagnostic = diagnostic.with_statement_id(statement_id);
    }
    if let Some(component) = data.component.as_deref() {
        diagnostic = diagnostic.with_component(component);
    }
    if let Some(path) = data.path.as_deref() {
        diagnostic = diagnostic.with_path(path);
    }
    if let Some(hint) = data.hint.as_deref() {
        diagnostic = diagnostic.with_hint(hint);
    }
    if let Some(tool_name) = data.tool_name.as_deref() {
        diagnostic = diagnostic.with_tool_name(tool_name);
    }
    if let Some(span) = data.span {
        diagnostic = diagnostic.with_span(span);
    }
    if data.warning {
        diagnostic = diagnostic.with_warning();
    }
    diagnostic
}

fn expects_warning(data: &DiagnosticData) -> bool {
    data.warning && data.code == codes::NO_ROOT
}

fn expected_keys(data: &DiagnosticData) -> Vec<&'static str> {
    let mut keys = vec!["source", "code"];
    if data.statement_id.is_some() {
        keys.push("statementId");
    }
    if data.component.is_some() {
        keys.push("component");
    }
    if data.path.is_some() {
        keys.push("path");
    }
    keys.push("message");
    if data.hint.is_some() {
        keys.push("hint");
    }
    if data.tool_name.is_some() {
        keys.push("toolName");
    }
    if expects_warning(data) {
        keys.push("severity");
    }
    keys
}

proptest! {
    #[test]
    fn arbitrary_diagnostic_serializes_deterministically_with_exact_shape(data in diagnostic_strategy()) {
        let diagnostic = build(&data);

        prop_assert_eq!(diagnostic.source(), data.source);
        prop_assert_eq!(diagnostic.code(), data.code.as_str());
        prop_assert_eq!(diagnostic.message(), data.message.as_str());
        prop_assert_eq!(diagnostic.statement_id(), data.statement_id.as_deref());
        prop_assert_eq!(diagnostic.component(), data.component.as_deref());
        prop_assert_eq!(diagnostic.path(), data.path.as_deref());
        prop_assert_eq!(diagnostic.hint(), data.hint.as_deref());
        prop_assert_eq!(diagnostic.tool_name(), data.tool_name.as_deref());
        prop_assert_eq!(diagnostic.span(), data.span);
        prop_assert_eq!(
            diagnostic.severity(),
            if expects_warning(&data) {
                Some(DiagnosticSeverity::Warning)
            } else {
                None
            }
        );

        let first = serde_json::to_string(&diagnostic).expect("serialize diagnostic");
        let second = serde_json::to_string(&diagnostic).expect("serialize diagnostic again");
        prop_assert_eq!(&first, &second);

        let value: Value = serde_json::from_str(&first).expect("wire JSON");
        let object = value.as_object().expect("wire error object");
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        prop_assert_eq!(keys, expected_keys(&data));
        prop_assert!(!object.contains_key("span"));

        prop_assert_eq!(
            object.get("source").and_then(Value::as_str),
            Some(diagnostic_source_wire(data.source))
        );
        prop_assert_eq!(
            object.get("code").and_then(Value::as_str),
            Some(data.code.as_str())
        );
        prop_assert_eq!(
            object.get("message").and_then(Value::as_str),
            Some(data.message.as_str())
        );
        prop_assert_eq!(
            object.get("statementId").and_then(Value::as_str),
            data.statement_id.as_deref()
        );
        prop_assert_eq!(
            object.get("component").and_then(Value::as_str),
            data.component.as_deref()
        );
        prop_assert_eq!(
            object.get("path").and_then(Value::as_str),
            data.path.as_deref()
        );
        prop_assert_eq!(
            object.get("hint").and_then(Value::as_str),
            data.hint.as_deref()
        );
        prop_assert_eq!(
            object.get("toolName").and_then(Value::as_str),
            data.tool_name.as_deref()
        );
        prop_assert_eq!(
            object.get("severity").and_then(Value::as_str),
            if expects_warning(&data) {
                Some("warning")
            } else {
                None
            }
        );
    }
}
