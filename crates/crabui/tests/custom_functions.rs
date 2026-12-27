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

fn library_with_param_functions() -> crabui::ValidatedLibrary {
    let text = common::load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    value["schema"]["functions"]["Format"] = serde_json::json!({
        "description": "Format a label",
        "params": {
            "type": "object",
            "properties": {
                "label": { "type": "string" },
                "tone": { "type": "string", "enum": ["gray", "red"], "default": "gray" },
                "suffix": { "type": "string" }
            },
            "required": ["label"]
        },
        "returns": { "type": "string" }
    });
    value["functions"]["Format"] = serde_json::json!({
        "signature": "Format(label: string, tone?: \"gray\" | \"red\", suffix?: string) → string",
        "description": "Format a label"
    });
    value["schema"]["functions"]["Keep"] = serde_json::json!({
        "description": "Keep an array",
        "params": {
            "type": "object",
            "properties": {
                "items": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["items"]
        },
        "returns": { "type": "array", "items": { "type": "string" } }
    });
    value["functions"]["Keep"] = serde_json::json!({
        "signature": "Keep(items: string[]) → string[]",
        "description": "Keep an array"
    });
    value["schema"]["functions"]["Submit"] = serde_json::json!({
        "description": "Submit a structured payload",
        "params": {
            "type": "object",
            "properties": {
                "payload": {
                    "type": "object",
                    "properties": {
                        "qty": { "type": "number" },
                        "meta": {
                            "type": "object",
                            "properties": { "name": { "type": "string" } },
                            "required": ["name"]
                        },
                        "tags": {
                            "type": "array",
                            "items": { "type": "string" }
                        }
                    },
                    "required": ["qty"],
                    "additionalProperties": false
                }
            },
            "required": ["payload"]
        },
        "returns": { "type": "string" }
    });
    value["functions"]["Submit"] = serde_json::json!({
        "signature": "Submit(payload: object) → string",
        "description": "Submit a structured payload"
    });
    crabui::LibrarySpec::from_json_str(&value.to_string())
        .expect("parse library")
        .validate()
        .expect("valid library")
}

fn child_props(node: &Node) -> Vec<(String, Option<String>)> {
    let component = match node {
        Node::Component(component) => component,
        other => panic!("expected child component, got {other:?}"),
    };
    component
        .props()
        .iter()
        .map(|prop| {
            let value = match prop.value() {
                Node::Value(Value::String(text)) => Some(text.clone()),
                Node::Value(Value::Null) => None,
                other => panic!("expected string or null prop, got {other:?}"),
            };
            (prop.name().to_owned(), value)
        })
        .collect()
}

fn children(snapshot: &crabui::ProgramSnapshot) -> &[Node] {
    let root = match snapshot.evaluated_tree().root().expect("root") {
        Node::Component(component) => component,
        other => panic!("expected root component, got {other:?}"),
    };
    root.children()
}

fn format_functions() -> CustomFunctions {
    let mut functions = CustomFunctions::new();
    functions.insert("Format", |args: &[Value]| {
        let label = match args.first() {
            Some(Value::String(text)) => text.clone(),
            other => format!("bad-label:{other:?}"),
        };
        let tone = match args.get(1) {
            Some(Value::String(text)) => text.clone(),
            None | Some(Value::Null) => "none".to_owned(),
            other => format!("bad-tone:{other:?}"),
        };
        let suffix = match args.get(2) {
            Some(Value::String(text)) => text.clone(),
            None | Some(Value::Null) => "missing".to_owned(),
            other => format!("bad-suffix:{other:?}"),
        };
        Ok(Value::String(format!("{label}|{tone}|{suffix}")))
    });
    functions.insert("Keep", |args: &[Value]| match args {
        [Value::Array(items)] => Ok(Value::Array(items.clone())),
        other => Err(CustomFunctionError::new(format!(
            "unexpected args: {other:?}"
        ))),
    });
    functions
}

#[test]
fn custom_function_literal_arguments_report_parser_codes_and_recover_like_components() {
    let library = load_validated_library();
    let functions = upper_functions();
    let source = "root = Stack([a, b, c])\na = Input(\"a\", @Upper(\"x\", \"y\"))\nb = Input(\"b\", @Upper(3))\nc = Input(\"c\", @Upper())\n";
    let snapshot = parse_with_functions(source, &library, &functions);
    let kid_props: Vec<Vec<(String, Option<String>)>> =
        children(&snapshot).iter().map(child_props).collect();
    assert_eq!(
        kid_props.iter().map(Vec::as_slice).collect::<Vec<_>>(),
        vec![
            [
                ("name".to_owned(), Some("a".to_owned())),
                ("placeholder".to_owned(), Some("X".to_owned())),
            ]
            .as_slice(),
            [("name".to_owned(), Some("b".to_owned()))].as_slice(),
            [("name".to_owned(), Some("c".to_owned()))].as_slice(),
        ]
    );

    let mut codes_seen: Vec<(&str, Option<&str>, DiagnosticSource)> = snapshot
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code(),
                diagnostic.statement_id(),
                diagnostic.source(),
            )
        })
        .collect();
    codes_seen.sort_by_key(|(code, statement, _)| (*code, *statement));
    assert_eq!(
        codes_seen,
        vec![
            (codes::EXCESS_ARGS, Some("a"), DiagnosticSource::Parser),
            (codes::MISSING_REQUIRED, Some("c"), DiagnosticSource::Parser),
            (codes::TYPE_MISMATCH, Some("b"), DiagnosticSource::Parser),
        ]
    );

    // Literal-time checks do not require a host implementation.
    let unregistered = parse(source, &library);
    for code in [
        codes::EXCESS_ARGS,
        codes::TYPE_MISMATCH,
        codes::MISSING_REQUIRED,
    ] {
        assert!(
            unregistered
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code() == code && diagnostic.statement_id().is_some()),
            "parse without host implementations still reports literal {code}: {:?}",
            unregistered.diagnostics()
        );
    }
}

#[test]
fn custom_function_literal_null_required_reports_null_required() {
    let library = load_validated_library();
    let source = "root = Stack([t])\nt = Text(@Upper(null) == null ? \"null\" : \"other\")\n";
    let snapshot = parse_with_functions(source, &library, &upper_functions());
    assert_eq!(text_prop(&snapshot).map(as_text), Some("null"));
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::NULL_REQUIRED)
        .expect("literal null-required diagnostic");
    assert_eq!(diagnostic.source(), DiagnosticSource::Parser);
    assert_eq!(diagnostic.statement_id(), Some("t"));
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );
}

#[test]
fn custom_function_runtime_argument_failure_reports_runtime_error() {
    let library = load_validated_library();
    let source = "root = Stack([t])\nt = Text(@Upper(1 + 2) == null ? \"null\" : \"other\")\n";
    let snapshot = parse_with_functions(source, &library, &upper_functions());
    assert_eq!(text_prop(&snapshot).map(as_text), Some("null"));
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR)
        .expect("runtime-error for runtime argument mismatch");
    assert_eq!(diagnostic.source(), DiagnosticSource::Runtime);
    assert_eq!(diagnostic.statement_id(), Some("t"));
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::TYPE_MISMATCH)
    );
}

#[test]
fn custom_function_required_runtime_null_evaluates_to_null_without_error() {
    let library = load_validated_library();
    let source = "root = Stack([a, b, t])\na = Input(\"a\", @Upper($unset))\nb = Input(\"b\", @Upper(missing))\nt = Text(@Upper($unset) == null ? \"null\" : \"other\")\n";
    let snapshot = parse_with_functions(source, &library, &upper_functions());
    let kids = children(&snapshot);
    assert_eq!(kids.len(), 3);
    assert_eq!(
        child_props(&kids[0]),
        vec![("name".to_owned(), Some("a".to_owned()))]
    );
    assert_eq!(
        child_props(&kids[1]),
        vec![("name".to_owned(), Some("b".to_owned()))]
    );
    assert_eq!(
        child_props(&kids[2]),
        vec![("text".to_owned(), Some("null".to_owned()))]
    );
    assert!(
        snapshot.diagnostics().is_empty(),
        "null required runtime argument must not report an error: {:?}",
        snapshot.diagnostics()
    );
    assert!(snapshot.unresolved().iter().any(|name| name == "missing"));
}

#[test]
fn custom_function_defaults_and_optional_recovery_match_component_validation() {
    let library = library_with_param_functions();
    let functions = format_functions();

    let omitted = parse_with_functions(
        "root = Stack([Text(@Format(\"hi\"))])\n",
        &library,
        &functions,
    );
    assert_eq!(text_prop(&omitted).map(as_text), Some("hi|gray|missing"));
    assert!(
        omitted.diagnostics().is_empty(),
        "missing optional params should use defaults or omit cleanly: {:?}",
        omitted.diagnostics()
    );

    let null_optional = parse_with_functions(
        "root = Stack([Text(@Format(\"hi\", null, null))])\n",
        &library,
        &functions,
    );
    assert_eq!(
        text_prop(&null_optional).map(as_text),
        Some("hi|gray|missing")
    );
    assert!(null_optional.diagnostics().is_empty());

    let literal_optional_invalid = parse_with_functions(
        "root = Stack([Text(@Format(\"hi\", 5))])\n",
        &library,
        &functions,
    );
    assert_eq!(
        text_prop(&literal_optional_invalid).map(as_text),
        Some("hi|gray|missing")
    );
    let diagnostic = literal_optional_invalid
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .expect("literal optional type-mismatch");
    assert_eq!(diagnostic.source(), DiagnosticSource::Parser);
    assert!(
        diagnostic
            .path()
            .is_some_and(|path| path.ends_with("/tone")),
        "expected /tone path: {:?}",
        diagnostic.path()
    );

    let runtime_optional_invalid = parse_with_functions(
        "root = Stack([Text(@Format(\"hi\", \"x\" + \"\"))])\n",
        &library,
        &functions,
    );
    assert_eq!(
        text_prop(&runtime_optional_invalid).map(as_text),
        Some("hi|gray|missing")
    );
    assert!(
        runtime_optional_invalid
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR
                && diagnostic.source() == DiagnosticSource::Runtime),
        "runtime enum mismatch must report runtime-error: {:?}",
        runtime_optional_invalid.diagnostics()
    );

    let runtime_optional_omitted = parse_with_functions(
        "root = Stack([Text(@Format(\"hi\", \"red\", 1 + 4))])\n",
        &library,
        &functions,
    );
    assert_eq!(
        text_prop(&runtime_optional_omitted).map(as_text),
        Some("hi|red|missing")
    );
    assert!(
        runtime_optional_omitted
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR),
        "invalid optional runtime argument is left out with runtime-error: {:?}",
        runtime_optional_omitted.diagnostics()
    );

    let required_literal_invalid = parse_with_functions(
        "root = Stack([t])\nt = Text(@Format(5) == null ? \"null\" : \"other\")\n",
        &library,
        &functions,
    );
    assert_eq!(
        text_prop(&required_literal_invalid).map(as_text),
        Some("null")
    );
    assert!(
        required_literal_invalid
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH
                && diagnostic.source() == DiagnosticSource::Parser),
        "invalid required literal fails the call: {:?}",
        required_literal_invalid.diagnostics()
    );
}

#[test]
fn custom_function_array_arguments_filter_invalid_items_and_returns_are_checked() {
    let library = library_with_param_functions();
    let functions = format_functions();

    let filtered = parse_with_functions(
        "root = Stack([Text(@Count(@Keep([\"a\", 2])) + \"\")])\n",
        &library,
        &functions,
    );
    assert_eq!(text_prop(&filtered).map(as_text), Some("1"));
    let literal_diagnostic = filtered
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .expect("literal invalid array item type-mismatch");
    assert_eq!(literal_diagnostic.source(), DiagnosticSource::Parser);
    assert!(
        literal_diagnostic
            .path()
            .is_some_and(|path| path.ends_with("/items/1")),
        "expected /items/1 path: {:?}",
        literal_diagnostic.path()
    );

    let runtime_filtered = parse_with_functions(
        "root = Stack([Text(@Count(@Keep([\"a\", 1 + 1])) + \"\")])\n",
        &library,
        &functions,
    );
    assert_eq!(text_prop(&runtime_filtered).map(as_text), Some("1"));
    assert!(
        runtime_filtered
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR),
        "runtime invalid array item reports runtime-error: {:?}",
        runtime_filtered.diagnostics()
    );

    let mut wrong_return_functions = format_functions();
    wrong_return_functions.insert("Keep", |_args: &[Value]| {
        Ok(Value::Array(vec![Value::from_f64(1.0)]))
    });
    let invalid_return = parse_with_functions(
        "root = Stack([t])\nt = Text(@Keep([\"a\"]) == null ? \"null\" : \"other\")\n",
        &library,
        &wrong_return_functions,
    );
    assert_eq!(text_prop(&invalid_return).map(as_text), Some("null"));
    assert!(
        invalid_return
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR),
        "array return item type mismatch must report runtime-error: {:?}",
        invalid_return.diagnostics()
    );
}

fn library_with_constrained_return_schemas() -> crabui::ValidatedLibrary {
    let text = common::load_library_text();
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("fixture library JSON");
    let functions = [
        (
            "AtLeastTwo",
            serde_json::json!({
                "type": "array",
                "items": {"type": "string"},
                "minItems": 2
            }),
        ),
        (
            "AtMostTwo",
            serde_json::json!({
                "type": "array",
                "items": {"type": "string"},
                "maxItems": 2
            }),
        ),
        (
            "Pair",
            serde_json::json!({
                "type": "array",
                "items": [{"type": "string"}, {"type": "number"}],
                "minItems": 2,
                "maxItems": 2
            }),
        ),
        (
            "Record",
            serde_json::json!({
                "properties": {"name": {"type": "string"}},
                "required": ["name"]
            }),
        ),
        (
            "ShortText",
            serde_json::json!({
                "type": "string",
                "minLength": 3
            }),
        ),
        (
            "BoundedText",
            serde_json::json!({
                "type": "string",
                "maxLength": 3
            }),
        ),
        (
            "PatternText",
            serde_json::json!({
                "type": "string",
                "pattern": "^[a-z]+$"
            }),
        ),
        (
            "BoundedNumber",
            serde_json::json!({
                "type": "number",
                "minimum": 2,
                "maximum": 4
            }),
        ),
        (
            "OpenRange",
            serde_json::json!({
                "type": "number",
                "exclusiveMinimum": 2,
                "exclusiveMaximum": 4
            }),
        ),
        (
            "EvenNumber",
            serde_json::json!({
                "type": "number",
                "multipleOf": 2
            }),
        ),
        (
            "IntegerReturn",
            serde_json::json!({
                "type": "integer"
            }),
        ),
        (
            "DeepArray",
            serde_json::json!({
                "type": "array"
            }),
        ),
    ];
    for (name, returns) in functions {
        value["schema"]["functions"][name] = serde_json::json!({
            "description": format!("Synthetic {name} function"),
            "params": {"type": "object", "properties": {}},
            "returns": returns
        });
        value["functions"][name] = serde_json::json!({
            "signature": format!("{name}() → any"),
            "description": format!("Synthetic {name} function")
        });
    }
    crabui::LibrarySpec::from_json_value(value)
        .expect("extended library spec")
        .validate()
        .expect("valid extended library")
}

fn parse_constrained_return(
    library: &crabui::ValidatedLibrary,
    name: &str,
    value: Value,
) -> crabui::ProgramSnapshot {
    let mut functions = CustomFunctions::new();
    functions.insert(name, move |_args: &[Value]| Ok(value.clone()));
    let source = format!("root = Stack([t])\nt = Text(@{name}() == null ? \"null\" : \"value\")\n");
    parse_with_functions(&source, library, &functions)
}

fn assert_runtime_error(snapshot: &crabui::ProgramSnapshot, context: &str) {
    assert_eq!(text_prop(snapshot).map(as_text), Some("null"), "{context}");
    let diagnostic = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR)
        .unwrap_or_else(|| {
            panic!(
                "{context}: expected runtime-error, got {:?}",
                snapshot.diagnostics()
            )
        });
    assert_eq!(diagnostic.source(), DiagnosticSource::Runtime, "{context}");
    assert_eq!(diagnostic.statement_id(), Some("t"), "{context}");
}

#[test]
fn custom_function_return_schema_constraints_apply_conjunctively() {
    let library = library_with_constrained_return_schemas();

    let short = parse_constrained_return(
        &library,
        "AtLeastTwo",
        Value::Array(vec![Value::String("x".to_owned())]),
    );
    assert_runtime_error(&short, "minItems failure");
    let valid_min = parse_constrained_return(
        &library,
        "AtLeastTwo",
        Value::Array(vec![
            Value::String("x".to_owned()),
            Value::String("y".to_owned()),
        ]),
    );
    assert_eq!(
        text_prop(&valid_min).map(as_text),
        Some("value"),
        "valid minItems return is accepted"
    );
    assert!(
        valid_min
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );

    let long = parse_constrained_return(
        &library,
        "AtMostTwo",
        Value::Array(vec![
            Value::String("x".to_owned()),
            Value::String("y".to_owned()),
            Value::String("z".to_owned()),
        ]),
    );
    assert_runtime_error(&long, "maxItems failure");

    let short_tuple = parse_constrained_return(
        &library,
        "Pair",
        Value::Array(vec![Value::String("x".to_owned())]),
    );
    assert_runtime_error(&short_tuple, "tuple minItems failure");
    let valid_tuple = parse_constrained_return(
        &library,
        "Pair",
        Value::Array(vec![Value::String("x".to_owned()), Value::from_f64(2.0)]),
    );
    assert_eq!(
        text_prop(&valid_tuple).map(as_text),
        Some("value"),
        "valid tuple return is accepted"
    );
    assert!(
        valid_tuple
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );
    let long_tuple = parse_constrained_return(
        &library,
        "Pair",
        Value::Array(vec![
            Value::String("x".to_owned()),
            Value::from_f64(2.0),
            Value::Bool(true),
        ]),
    );
    assert_runtime_error(&long_tuple, "tuple maxItems failure");

    let missing_required =
        parse_constrained_return(&library, "Record", Value::Object(crabui::Object::new()));
    assert_runtime_error(&missing_required, "object required failure");
    let mut object = crabui::Object::new();
    object.insert("name", Value::String("ok".to_owned()));
    let valid_object = parse_constrained_return(&library, "Record", Value::Object(object));
    assert_eq!(
        text_prop(&valid_object).map(as_text),
        Some("value"),
        "valid object return is accepted"
    );
    assert!(
        valid_object
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );
}

#[test]
fn custom_function_return_schema_scalar_constraints_apply_conjunctively() {
    let library = library_with_constrained_return_schemas();

    let short = parse_constrained_return(&library, "ShortText", Value::String("x".to_owned()));
    assert_runtime_error(&short, "minLength failure");
    let unicode_too_short =
        parse_constrained_return(&library, "ShortText", Value::String("😀😀".to_owned()));
    assert_runtime_error(&unicode_too_short, "minLength counts Unicode scalar values");
    let valid_min =
        parse_constrained_return(&library, "ShortText", Value::String("😀😀a".to_owned()));
    assert_eq!(
        text_prop(&valid_min).map(as_text),
        Some("value"),
        "valid minLength return is accepted"
    );
    assert!(
        valid_min
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );

    let long = parse_constrained_return(&library, "BoundedText", Value::String("abcd".to_owned()));
    assert_runtime_error(&long, "maxLength failure");
    let valid_max =
        parse_constrained_return(&library, "BoundedText", Value::String("abc".to_owned()));
    assert_eq!(
        text_prop(&valid_max).map(as_text),
        Some("value"),
        "valid maxLength return is accepted"
    );
    assert!(
        valid_max
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );

    let pattern_mismatch =
        parse_constrained_return(&library, "PatternText", Value::String("ABC".to_owned()));
    assert_runtime_error(&pattern_mismatch, "pattern failure");
    let pattern_match =
        parse_constrained_return(&library, "PatternText", Value::String("abc".to_owned()));
    assert_eq!(
        text_prop(&pattern_match).map(as_text),
        Some("value"),
        "valid pattern return is accepted"
    );
    assert!(
        pattern_match
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );

    let too_small = parse_constrained_return(&library, "BoundedNumber", Value::from_f64(1.0));
    assert_runtime_error(&too_small, "minimum failure");
    let too_large = parse_constrained_return(&library, "BoundedNumber", Value::from_f64(5.0));
    assert_runtime_error(&too_large, "maximum failure");
    let in_range = parse_constrained_return(&library, "BoundedNumber", Value::from_f64(3.0));
    assert_eq!(
        text_prop(&in_range).map(as_text),
        Some("value"),
        "valid numeric bounds return is accepted"
    );
    assert!(
        in_range
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );

    let exclusive_min = parse_constrained_return(&library, "OpenRange", Value::from_f64(2.0));
    assert_runtime_error(&exclusive_min, "exclusiveMinimum failure");
    let exclusive_max = parse_constrained_return(&library, "OpenRange", Value::from_f64(4.0));
    assert_runtime_error(&exclusive_max, "exclusiveMaximum failure");
    let open_range_ok = parse_constrained_return(&library, "OpenRange", Value::from_f64(3.0));
    assert_eq!(
        text_prop(&open_range_ok).map(as_text),
        Some("value"),
        "valid exclusive bounds return is accepted"
    );
    assert!(
        open_range_ok
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );

    let not_multiple = parse_constrained_return(&library, "EvenNumber", Value::from_f64(3.0));
    assert_runtime_error(&not_multiple, "multipleOf failure");
    let multiple_ok = parse_constrained_return(&library, "EvenNumber", Value::from_f64(4.0));
    assert_eq!(
        text_prop(&multiple_ok).map(as_text),
        Some("value"),
        "valid multipleOf return is accepted"
    );
    assert!(
        multiple_ok
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );
}

#[test]
fn custom_function_object_arguments_validate_nested_properties() {
    let library = library_with_param_functions();
    let mut functions = CustomFunctions::new();
    functions.insert("Submit", |args: &[Value]| match args {
        [Value::Object(payload)] if payload.get("qty").is_some() => {
            Ok(Value::String("accepted".to_owned()))
        }
        _ => Err(CustomFunctionError::new("invalid payload")),
    });

    let valid = parse_with_functions(
        "root = Stack([t])\nt = Text(@Submit({qty: 2, meta: {name: \"ok\"}, tags: [\"a\"]}) == null ? \"null\" : \"value\")\n",
        &library,
        &functions,
    );
    assert_eq!(text_prop(&valid).map(as_text), Some("value"));
    assert!(
        valid.diagnostics().is_empty(),
        "valid nested object argument must be accepted: {:?}",
        valid.diagnostics()
    );

    let runtime_valid = parse_with_functions(
        "root = Stack([t])\nt = Text(@Submit({qty: 1 + 1}) == null ? \"null\" : \"value\")\n",
        &library,
        &functions,
    );
    assert_eq!(text_prop(&runtime_valid).map(as_text), Some("value"));
    assert!(runtime_valid.diagnostics().is_empty());

    let literal_invalid = parse_with_functions(
        "root = Stack([t])\nt = Text(@Submit({qty: \"bad\"}) == null ? \"null\" : \"value\")\n",
        &library,
        &functions,
    );
    assert_eq!(text_prop(&literal_invalid).map(as_text), Some("null"));
    let diagnostic = literal_invalid
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH)
        .expect("literal nested property mismatch");
    assert_eq!(diagnostic.source(), DiagnosticSource::Parser);
    assert_eq!(diagnostic.statement_id(), Some("t"));
    assert!(
        diagnostic
            .path()
            .is_some_and(|path| path.ends_with("/payload")),
        "expected /payload path: {:?}",
        diagnostic.path()
    );

    let runtime_invalid = parse_with_functions(
        "root = Stack([t])\nt = Text(@Submit({qty: \"b\" + \"ad\"}) == null ? \"null\" : \"value\")\n",
        &library,
        &functions,
    );
    assert_eq!(text_prop(&runtime_invalid).map(as_text), Some("null"));
    let diagnostic = runtime_invalid
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR)
        .expect("runtime nested property mismatch");
    assert_eq!(diagnostic.source(), DiagnosticSource::Runtime);
    assert_eq!(diagnostic.statement_id(), Some("t"));

    for source in [
        "root = Stack([t])\nt = Text(@Submit({qty: 1, meta: {}}) == null ? \"null\" : \"value\")\n",
        "root = Stack([t])\nt = Text(@Submit({qty: 1, extra: 2}) == null ? \"null\" : \"value\")\n",
        "root = Stack([t])\nt = Text(@Submit({qty: 1, tags: [1]}) == null ? \"null\" : \"value\")\n",
    ] {
        let snapshot = parse_with_functions(source, &library, &functions);
        assert_eq!(text_prop(&snapshot).map(as_text), Some("null"), "{source}");
        assert!(
            snapshot
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code() == codes::TYPE_MISMATCH
                    && diagnostic.source() == DiagnosticSource::Parser),
            "expected literal type-mismatch for {source}: {:?}",
            snapshot.diagnostics()
        );
    }
}

#[test]
fn custom_function_return_schema_integer_requires_integral_values() {
    let library = library_with_constrained_return_schemas();

    let fractional = parse_constrained_return(&library, "IntegerReturn", Value::from_f64(1.5));
    assert_runtime_error(&fractional, "fractional integer return failure");
    let integral = parse_constrained_return(&library, "IntegerReturn", Value::from_f64(2.0));
    assert_eq!(
        text_prop(&integral).map(as_text),
        Some("value"),
        "integral return is accepted for integer schema"
    );
    assert!(
        integral
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::RUNTIME_ERROR)
    );
}

#[test]
fn custom_function_deep_returns_are_bounded_before_builtins() {
    let library = library_with_constrained_return_schemas();
    let source = "$deep = @DeepArray()\n$rounded = @Round(@DeepArray())\n$each = @Each(@DeepArray(), \"t\", t)\n$filtered = @Filter(@DeepArray(), \"\", \"==\")\nroot = Stack([Text(\"ok\")])\n";

    let mut too_deep = CustomFunctions::new();
    too_deep.insert("DeepArray", |_args: &[Value]| {
        let mut value = Value::Null;
        for _ in 0..10_000 {
            value = Value::Array(vec![value]);
        }
        Ok(value)
    });
    let snapshot = parse_with_functions(source, &library, &too_deep);
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != codes::PARSE_EXCEPTION),
        "deep return must not abort evaluation: {:?}",
        snapshot.diagnostics()
    );
    let runtime_error = snapshot
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.code() == codes::RUNTIME_ERROR)
        .expect("deep custom-function return reports runtime-error");
    assert_eq!(runtime_error.source(), DiagnosticSource::Runtime);
    assert_eq!(snapshot.state_defaults().get("$deep"), Some(&Value::Null));
    assert_eq!(
        snapshot.state_defaults().get("$each"),
        Some(&Value::Array(Vec::new()))
    );
    assert_eq!(
        snapshot.state_defaults().get("$filtered"),
        Some(&Value::Array(Vec::new()))
    );
    let repeat = parse_with_functions(source, &library, &too_deep);
    assert_eq!(snapshot, repeat);
    let serialized = crabui::serialize(&snapshot, &library);
    assert!(serialized.contains("$deep = null"), "{serialized}");

    let depth = crabui::value::MAX_JSON_NESTING_DEPTH;
    let mut bounded = CustomFunctions::new();
    bounded.insert("DeepArray", move |_args: &[Value]| {
        let mut value = Value::from_f64(1.5);
        for _ in 0..depth {
            value = Value::Array(vec![value]);
        }
        Ok(value)
    });
    let bounded_source = "$v = @Round(@DeepArray())\nroot = Stack([Text(\"ok\")])\n";
    let bounded_snapshot = parse_with_functions(bounded_source, &library, &bounded);
    assert!(
        bounded_snapshot.diagnostics().is_empty(),
        "depth at bound must be accepted: {:?}",
        bounded_snapshot.diagnostics()
    );
    let mut expected = Value::from_f64(2.0);
    for _ in 0..depth {
        expected = Value::Array(vec![expected]);
    }
    assert_eq!(bounded_snapshot.state_defaults().get("$v"), Some(&expected));
}
