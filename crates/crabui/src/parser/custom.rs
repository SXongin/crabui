//! Synchronous host-supplied custom functions.
//!
//! A [`ValidatedLibrary`](crate::ValidatedLibrary) declares custom function
//! signatures, argument schemas, and return schemas. Hosts supply the
//! implementations through a [`CustomFunctions`] registry of
//! [`CustomFunction`] values. Functions are pure, synchronous, and receive
//! `Value` arguments positionally.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::value::Value;

/// A synchronous host-supplied OpenUI custom function.
///
/// Arguments are positional [`Value`]s in the key order of the function's
/// `params` definition. Returning an error is reported as `runtime-error` by
/// evaluation, and the call evaluates to null.
///
/// Implementations must be `Send + Sync` to be stored in [`CustomFunctions`];
/// closures over `Fn(&[Value]) -> Result<Value, CustomFunctionError> + Send +
/// Sync` implement this trait automatically.
pub trait CustomFunction {
    /// Evaluates the function for positional `args`.
    fn call(&self, args: &[Value]) -> Result<Value, CustomFunctionError>;
}

impl<F> CustomFunction for F
where
    F: Fn(&[Value]) -> Result<Value, CustomFunctionError> + Send + Sync,
{
    fn call(&self, args: &[Value]) -> Result<Value, CustomFunctionError> {
        self(args)
    }
}

impl<T> CustomFunction for Arc<T>
where
    T: CustomFunction + ?Sized,
{
    fn call(&self, args: &[Value]) -> Result<Value, CustomFunctionError> {
        (**self).call(args)
    }
}

/// Failure returned by a [`CustomFunction`] implementation.
///
/// The message is deterministic host-provided context attached to the
/// resulting `runtime-error` diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFunctionError {
    message: String,
}

impl CustomFunctionError {
    /// Creates a function error with a descriptive message.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Returns the host-provided failure message.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for CustomFunctionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CustomFunctionError {}

impl From<String> for CustomFunctionError {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

impl From<&str> for CustomFunctionError {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}

/// A registry of host-supplied [`CustomFunction`] implementations keyed by
/// declared function name.
///
/// The registry is `Clone + Send + Sync`; cloning it shares the `Arc`-backed
/// function values. Names are looked up case-sensitively and iteration order
/// is deterministic (sorted by name).
#[derive(Clone, Default)]
pub struct CustomFunctions {
    functions: BTreeMap<String, Arc<dyn CustomFunction + Send + Sync>>,
}

impl CustomFunctions {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a function under `name`, returning any replaced function.
    pub fn insert<F>(
        &mut self,
        name: impl Into<String>,
        function: F,
    ) -> Option<Arc<dyn CustomFunction + Send + Sync>>
    where
        F: CustomFunction + Send + Sync + 'static,
    {
        self.functions.insert(name.into(), Arc::new(function))
    }

    /// Looks up a function registered under `name`.
    pub fn get(&self, name: &str) -> Option<&Arc<dyn CustomFunction + Send + Sync>> {
        self.functions.get(name)
    }

    /// Returns `true` when `name` has a registered function.
    pub fn contains_key(&self, name: &str) -> bool {
        self.functions.contains_key(name)
    }

    /// Number of registered functions.
    pub fn len(&self) -> usize {
        self.functions.len()
    }

    /// Returns `true` when no functions are registered.
    pub fn is_empty(&self) -> bool {
        self.functions.is_empty()
    }

    /// Registered function names in deterministic sorted order.
    pub fn names(&self) -> impl Iterator<Item = &str> + '_ {
        self.functions.keys().map(String::as_str)
    }

    /// Removes a registered function, returning it when present.
    pub fn remove(&mut self, name: &str) -> Option<Arc<dyn CustomFunction + Send + Sync>> {
        self.functions.remove(name)
    }
}

impl fmt::Debug for CustomFunctions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_list().entries(self.names()).finish()
    }
}

impl<S, F> FromIterator<(S, F)> for CustomFunctions
where
    S: Into<String>,
    F: CustomFunction + Send + Sync + 'static,
{
    fn from_iter<T: IntoIterator<Item = (S, F)>>(iter: T) -> Self {
        let mut functions = Self::new();
        for (name, function) in iter {
            functions.insert(name, function);
        }
        functions
    }
}
