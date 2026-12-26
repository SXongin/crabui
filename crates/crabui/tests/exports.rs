//! Public-API tests for curated `crabui` crate-root re-exports.

use crabui::diagnostics::{Diagnostic as ModuleDiagnostic, DiagnosticSource as ModuleSource};
use crabui::limits::Limits as ModuleLimits;
use crabui::value::{Number as ModuleNumber, Object as ModuleObject, Value as ModuleValue};

#[test]
fn crate_root_reexports_primary_diagnostic_and_limit_types() {
    let diagnostic: crabui::Diagnostic = crabui::Diagnostic::new(
        crabui::DiagnosticSource::Parser,
        "parse-failed",
        "no statements",
    );
    let from_module: ModuleDiagnostic = diagnostic.clone();
    assert_eq!(from_module, diagnostic);

    let source: ModuleSource = crabui::DiagnosticSource::Runtime;
    assert_eq!(source, ModuleSource::Runtime);

    let limits: crabui::Limits = crabui::Limits::default().with_max_statements(7);
    let from_module_limits: ModuleLimits = limits.clone();
    assert_eq!(from_module_limits, limits);
}

#[test]
fn crate_root_reexports_value_vocabulary() {
    let number: crabui::Number = ModuleNumber::new(1.5).expect("finite");
    let object: crabui::Object = ModuleObject::new();
    let value: crabui::Value = ModuleValue::Number(number);
    assert_eq!(value, ModuleValue::Number(number));
    assert_eq!(object, ModuleObject::new());
}
