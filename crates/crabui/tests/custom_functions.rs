//! Public-API tests for the synchronous custom-function vocabulary.

use std::sync::Arc;

use crabui::value::{Number, Value};
use crabui::{CustomFunction, CustomFunctionError, CustomFunctions};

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
