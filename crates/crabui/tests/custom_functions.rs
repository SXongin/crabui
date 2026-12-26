//! Public-API tests for the synchronous custom-function vocabulary.

use std::sync::Arc;

use crabui::diagnostics::codes;
use crabui::parser::{Node, parse, parse_with_functions};
use crabui::value::{Number, Value};
use crabui::{CustomFunction, CustomFunctionError, CustomFunctions, DiagnosticSource, Limits};

#[allow(dead_code)]
mod common;

use common::load_validated_library;

fn assert_send_sync<T: Send + Sync>() {}
fn assert_clone<T: Clone>() {}

struct Double;

impl CustomFunction for Double {
    fn call(&self, args: &[Value]) -> Result<Value, CustomFunctionError> {
        match args {
            [Value::Number(value)] => Ok(Value::from_f64(value.as_f64() * 2.0)),
            _ => Err(CustomFunctionError::new("Double expects one number")),
        }
    }
}

fn constant_one(_args: &[Value]) -> Result<Value, CustomFunctionError> {
    Ok(Value::from_f64(1.0))
}

#[test]
fn registry_accepts_functions_closures_and_arc_values() {
    let mut functions = CustomFunctions::new();
    assert!(functions.is_empty());

    assert!(functions.insert("Double", Double).is_none());
    assert!(
        functions
            .insert("One", |_args: &[Value]| Ok(Value::from_f64(1.0)))
            .is_none()
    );
    assert!(
        functions
            .insert("Two", Arc::new(|_args: &[Value]| Ok(Value::from_f64(2.0))))
            .is_none()
    );
    assert!(
        functions
            .insert(
                "FnPointer",
                constant_one as fn(&[Value]) -> Result<Value, CustomFunctionError>
            )
            .is_none()
    );

    let one = functions.get("One").expect("One");
    assert_eq!(
        one.call(&[]).expect("call One"),
        Value::Number(Number::new(1.0).expect("finite"))
    );
    assert!(functions.contains_key("Double"));
    assert!(functions.contains_key("Two"));
    assert_eq!(functions.len(), 4);
    assert_eq!(
        functions.names().collect::<Vec<_>>(),
        ["Double", "FnPointer", "One", "Two"]
    );

    let replaced = functions
        .insert("One", |_args: &[Value]| Ok(Value::from_f64(9.0)))
        .expect("replaced entry");
    assert_eq!(
        replaced.call(&[]).expect("call old One"),
        Value::Number(Number::new(1.0).expect("finite"))
    );
    assert_eq!(
        functions
            .get("One")
            .expect("new One")
            .call(&[])
            .expect("call new One"),
        Value::Number(Number::new(9.0).expect("finite"))
    );

    assert!(functions.remove("Two").is_some());
    assert!(!functions.contains_key("Two"));
    assert_eq!(functions.len(), 3);
}

#[test]
fn registry_implements_from_iterator_for_entries() {
    let functions: CustomFunctions = [
        (
            "Double",
            Arc::new(Double) as Arc<dyn CustomFunction + Send + Sync>,
        ),
        (
            "Hello",
            Arc::new(|_args: &[Value]| Ok(Value::String("hello".to_owned())))
                as Arc<dyn CustomFunction + Send + Sync>,
        ),
    ]
    .into_iter()
    .collect();

    assert_eq!(functions.len(), 2);
    assert_eq!(functions.names().collect::<Vec<_>>(), ["Double", "Hello"]);
    assert_eq!(
        functions
            .get("Hello")
            .expect("Hello")
            .call(&[])
            .expect("call Hello"),
        Value::String("hello".to_owned())
    );

    let closures: CustomFunctions = [("Upper", |args: &[Value]| match args.first() {
        Some(Value::String(text)) => Ok(Value::String(text.to_uppercase())),
        _ => Err(CustomFunctionError::new("expected a string")),
    })]
    .into_iter()
    .collect();
    assert_eq!(
        closures
            .get("Upper")
            .expect("Upper")
            .call(&[Value::String("hi".to_owned())])
            .expect("call Upper"),
        Value::String("HI".to_owned())
    );
}

#[test]
fn registry_and_errors_are_send_sync_clone_and_debuggable() {
    assert_send_sync::<CustomFunctions>();
    assert_clone::<CustomFunctions>();
    assert_send_sync::<CustomFunctionError>();

    let mut functions = CustomFunctions::new();
    functions.insert("Double", Double);
    let cloned = functions.clone();
    assert_eq!(cloned.names().collect::<Vec<_>>(), ["Double"]);
    assert!(format!("{functions:?}").contains("Double"));

    let error = CustomFunctionError::new("host failed");
    assert_eq!(error.message(), "host failed");
    assert_eq!(error.to_string(), "host failed");
    let _: &dyn std::error::Error = &error;
    assert_eq!(CustomFunctionError::from("text").message(), "text");
    assert_eq!(
        CustomFunctionError::from("text".to_owned()).message(),
        "text"
    );
}

fn upper_functions() -> CustomFunctions {
    let mut functions = CustomFunctions::new();
    functions.insert("Upper", |args: &[Value]| match args {
        [Value::String(text)] => Ok(Value::String(text.to_uppercase())),
        _ => Err(CustomFunctionError::new("Upper expects one string")),
    });
    functions
}

fn text_prop(snapshot: &crabui::ProgramSnapshot) -> Option<&Node> {
    let root = match snapshot.evaluated_tree().root()? {
        Node::Component(component) => component,
        _ => return None,
    };
    let text = root.children().first()?;
    match text {
        Node::Component(component) => component.prop("text"),
        _ => None,
    }
}

fn as_text(node: &Node) -> &str {
    match node {
        Node::Value(Value::String(text)) => text,
        other => panic!("expected string text node, got {other:?}"),
    }
}

#[test]
fn parse_with_functions_invokes_registered_custom_functions_with_value_arguments() {
    let library = load_validated_library();
    let functions = upper_functions();
    let snapshot = parse_with_functions(
        "root = Stack([Text(@Upper(\"hi\")), Text(@Upper(\"MiXeD\") + \"!\")])\n",
        &library,
        &functions,
    );

    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::UNKNOWN_FUNCTION),
        "declared registered function must not be unknown: {:?}",
        snapshot.diagnostics()
    );
    let root = match snapshot.evaluated_tree().root().expect("root") {
        Node::Component(component) => component,
        other => panic!("expected component root, got {other:?}"),
    };
    let first = match &root.children()[0] {
        Node::Component(component) => component,
        other => panic!("expected component child, got {other:?}"),
    };
    let second = match &root.children()[1] {
        Node::Component(component) => component,
        other => panic!("expected component child, got {other:?}"),
    };
    assert_eq!(first.prop("text").map(as_text), Some("HI"));
    assert_eq!(second.prop("text").map(as_text), Some("MIXED!"));
}

#[test]
fn parse_without_functions_stays_usable_for_declared_custom_functions() {
    let library = load_validated_library();
    let snapshot = parse(
        "root = Stack([t])\nt = Text(@Upper(\"hi\") == null ? \"null\" : \"value\")\n",
        &library,
    );
    assert_eq!(text_prop(&snapshot).map(as_text), Some("null"));
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::UNKNOWN_FUNCTION
                && diagnostic.code() != codes::RUNTIME_ERROR),
        "parse without host implementations must stay quiet for declared functions: {:?}",
        snapshot.diagnostics()
    );
}

#[test]
fn host_function_error_and_panic_report_runtime_error_and_evaluate_to_null() {
    let library = load_validated_library();
    let source = "root = Stack([t])\nt = Text(@Upper(\"hi\") == null ? \"null\" : \"value\")\n";

    let mut error_functions = CustomFunctions::new();
    error_functions.insert("Upper", |_args: &[Value]| {
        Err::<Value, CustomFunctionError>(CustomFunctionError::new("host failure"))
    });
    let failed = parse_with_functions(source, &library, &error_functions);
    assert_eq!(text_prop(&failed).map(as_text), Some("null"));
    let diagnostic = failed
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR)
        .expect("runtime-error for host failure");
    assert_eq!(diagnostic.source(), DiagnosticSource::Runtime);
    assert_eq!(diagnostic.statement_id(), Some("t"));
    assert_eq!(diagnostic.severity(), None);
    assert!(diagnostic.message().contains("host failure"));

    let mut panic_functions = CustomFunctions::new();
    panic_functions.insert(
        "Upper",
        |_args: &[Value]| -> Result<Value, CustomFunctionError> { panic!("host panic") },
    );
    let panicked = parse_with_functions(source, &library, &panic_functions);
    assert_eq!(text_prop(&panicked).map(as_text), Some("null"));
    assert!(
        panicked
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR
                && diagnostic.source() == DiagnosticSource::Runtime),
        "a panicking host function must be contained as runtime-error: {:?}",
        panicked.diagnostics()
    );
}

#[test]
fn custom_function_return_schema_mismatch_reports_runtime_error_and_null() {
    let library = load_validated_library();
    let source = "root = Stack([t])\nt = Text(@Upper(\"hi\") == null ? \"null\" : \"value\")\n";

    let mut functions = CustomFunctions::new();
    functions.insert("Upper", |_args: &[Value]| Ok(Value::from_f64(42.0)));

    let snapshot = parse_with_functions(source, &library, &functions);
    assert_eq!(text_prop(&snapshot).map(as_text), Some("null"));
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR)
        .expect("runtime-error for return mismatch");
    assert_eq!(diagnostic.source(), DiagnosticSource::Runtime);
    assert_eq!(diagnostic.statement_id(), Some("t"));
}

#[test]
fn parse_with_functions_respects_explicit_limits() {
    let library = load_validated_library();
    let functions = upper_functions();
    let source = "root = Stack([Text(@Upper(\"hi\"))])\n";
    let snapshot = crabui::parser::parse_with_functions_and_limits(
        source,
        &library,
        &functions,
        &Limits::default()
            .with_max_statements(0)
            .with_max_eval_steps(0),
    );
    assert_eq!(text_prop(&snapshot).map(as_text), Some("HI"));
}
