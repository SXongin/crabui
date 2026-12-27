//! Public-API tests for curated `crabui` crate-root re-exports.

use crabui::diagnostics::{Diagnostic as ModuleDiagnostic, DiagnosticSource as ModuleSource};
use crabui::limits::Limits as ModuleLimits;
use crabui::parser::{
    CustomFunction as ModuleCustomFunction, CustomFunctionError as ModuleCustomFunctionError,
    CustomFunctions as ModuleCustomFunctions,
};
use crabui::validation::{
    ValidationResult as ModuleValidationResult, ValidationRule as ModuleValidationRule,
};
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

#[test]
fn crate_root_reexports_parser_and_evaluated_tree_vocabulary() {
    let _: fn(&str, &crabui::ValidatedLibrary) -> crabui::ProgramSnapshot = crabui::parse;
    let _: fn(&str, &crabui::ValidatedLibrary, &crabui::Limits) -> crabui::ProgramSnapshot =
        crabui::parse_with;
    let _: fn(&str, &str, &crabui::ValidatedLibrary) -> crabui::MergeResult =
        crabui::merge_statements;
    let _: fn(&str, &str, &crabui::ValidatedLibrary) -> crabui::parser::MergeResult =
        crabui::parser::merge_statements;
    let _: Option<crabui::MergeResult> = None;

    let kind: crabui::StatementKind = crabui::parser::StatementKind::Value;
    assert_eq!(kind, crabui::StatementKind::Value);

    let _: Option<crabui::StatementSummary> = None;
    let _: Option<crabui::EvaluatedTree> = None;
    let _: Option<crabui::Node> = None;
    let _: Option<crabui::ComponentInstance> = None;
    let _: Option<crabui::EvaluatedProp> = None;
    let _: Option<crabui::Binding> = None;
    let _: Option<crabui::EvaluatedAction> = None;
    let _: Option<crabui::ActionCall> = None;
    let _: Option<crabui::InstancePath> = None;
    let span: crabui::Span = crabui::diagnostics::Span::new(1, 2);
    assert_eq!(span.start(), 1);
}

#[test]
fn crate_root_reexports_custom_function_vocabulary_and_evaluation_entry() {
    let _: Option<Box<dyn crabui::CustomFunction + Send + Sync>> = None;
    let _: Option<crabui::CustomFunctionError> = None;
    let _: Option<crabui::CustomFunctions> = None;
    let _: Option<Box<dyn ModuleCustomFunction + Send + Sync>> = None;
    let _: Option<ModuleCustomFunctionError> = None;
    let _: Option<ModuleCustomFunctions> = None;

    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<crabui::CustomFunctions>();

    let _: fn(
        &str,
        &crabui::ValidatedLibrary,
        &crabui::CustomFunctions,
    ) -> crabui::ProgramSnapshot = crabui::parse_with_functions;
    let _: fn(
        &str,
        &crabui::ValidatedLibrary,
        &crabui::CustomFunctions,
        &crabui::Limits,
    ) -> crabui::ProgramSnapshot = crabui::parse_with_functions_and_limits;
}

#[test]
fn crate_root_reexports_serialization_entry_points() {
    let _: fn(&crabui::ProgramSnapshot, &crabui::ValidatedLibrary) -> String = crabui::serialize;
    let _: fn(&crabui::EvaluatedTree, &crabui::Object, &crabui::ValidatedLibrary) -> String =
        crabui::serialize_tree;
    let _: fn(&crabui::ProgramSnapshot, &crabui::ValidatedLibrary) -> String =
        crabui::serialize::serialize;
    let _: fn(&crabui::EvaluatedTree, &crabui::Object, &crabui::ValidatedLibrary) -> String =
        crabui::serialize::serialize_tree;
}

#[test]
fn crate_root_reexports_validation_vocabulary_and_checker() {
    let _: fn(&crabui::Value, &crabui::Value, &crabui::Limits) -> crabui::ValidationResult =
        crabui::validate_value;
    let _: fn(&crabui::Value, &crabui::Value, &crabui::Limits) -> ModuleValidationResult =
        crabui::validation::validate_value;
    let rule: crabui::ValidationRule = ModuleValidationRule::Pattern;
    assert_eq!(rule, crabui::ValidationRule::Pattern);
    assert_eq!(rule.name(), "pattern");
    assert_eq!(crabui::ValidationResult::Pass, ModuleValidationResult::Pass);
}
