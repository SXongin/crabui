//! Runtime configuration and construction-time validation errors.

use std::fmt;

use crate::library::{ValidatedComponent, ValidatedLibrary};
use crate::limits::Limits;
use crate::parser::CustomFunctions;

use super::profile::RuntimeProfile;
use crate::effects::ToolCatalog;

/// Host configuration supplied to [`Runtime::new`](super::Runtime::new).
///
/// The default configuration uses a neutral profile (no form/field roles), an
/// empty tool catalog, no custom functions, and default [`Limits`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct RuntimeConfig {
    /// Channel-supplied runtime profile mapping library components to
    /// form/field/trigger roles.
    pub profile: RuntimeProfile,
    /// Ordered, case-sensitive host tool catalog.
    pub tools: ToolCatalog,
    /// Synchronous host-supplied custom functions.
    pub custom_functions: CustomFunctions,
    /// Safety limits applied to parsing and each runtime revision.
    pub limits: Limits,
}

impl RuntimeConfig {
    /// Creates the default neutral runtime configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the runtime profile.
    #[must_use]
    pub fn with_profile(mut self, profile: RuntimeProfile) -> Self {
        self.profile = profile;
        self
    }

    /// Sets the host tool catalog.
    #[must_use]
    pub fn with_tools(mut self, tools: ToolCatalog) -> Self {
        self.tools = tools;
        self
    }

    /// Sets the synchronous custom function registry.
    #[must_use]
    pub fn with_custom_functions(mut self, custom_functions: CustomFunctions) -> Self {
        self.custom_functions = custom_functions;
        self
    }

    /// Sets the safety limits.
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }
}

/// Deterministic error returned when a [`RuntimeConfig`] is invalid for a
/// [`ValidatedLibrary`](crate::ValidatedLibrary).
///
/// Construction rejects profiles that refer to unknown components or props and
/// conflicting form/field/trigger mappings. Codes are stable strings:
/// `unknown-component`, `unknown-prop`, and `conflicting-mapping`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    code: &'static str,
    component: Option<String>,
    prop: Option<String>,
    message: String,
}

impl ConfigError {
    pub(crate) fn unknown_component(component: &str) -> Self {
        Self {
            code: "unknown-component",
            component: Some(component.to_owned()),
            prop: None,
            message: format!("runtime profile refers to unknown component \"{component}\""),
        }
    }

    pub(crate) fn unknown_prop(component: &str, prop: &str) -> Self {
        Self {
            code: "unknown-prop",
            component: Some(component.to_owned()),
            prop: Some(prop.to_owned()),
            message: format!(
                "runtime profile refers to unknown prop \"{prop}\" on component \"{component}\""
            ),
        }
    }

    pub(crate) fn conflicting_mapping(message: impl Into<String>) -> Self {
        Self {
            code: "conflicting-mapping",
            component: None,
            prop: None,
            message: message.into(),
        }
    }

    /// Stable error code.
    pub fn code(&self) -> &str {
        self.code
    }

    /// Deterministic English error message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Offending component name, when the error names one.
    pub fn component(&self) -> Option<&str> {
        self.component.as_deref()
    }

    /// Offending prop name, when the error names one.
    pub fn prop(&self) -> Option<&str> {
        self.prop.as_deref()
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ConfigError {}

pub(crate) fn validate_profile(
    library: &ValidatedLibrary,
    profile: &RuntimeProfile,
) -> Result<(), ConfigError> {
    for (index, form) in profile.forms().iter().enumerate() {
        if profile.field_component(&form.component).is_some() {
            return Err(ConfigError::conflicting_mapping(format!(
                "component \"{}\" is mapped as both a form and a field",
                form.component
            )));
        }
        if profile.forms()[..index]
            .iter()
            .any(|earlier| earlier.component == form.component)
        {
            return Err(ConfigError::conflicting_mapping(format!(
                "component \"{}\" has more than one form mapping",
                form.component
            )));
        }
        let component = require_component(library, &form.component)?;
        require_prop(component, &form.name_prop)?;
        if let Some(action_prop) = &form.action_prop {
            require_prop(component, action_prop)?;
        }
        if let Some(title_prop) = &form.title_prop {
            require_prop(component, title_prop)?;
        }
        if let Some(submit_prop) = &form.submit_prop {
            require_prop(component, submit_prop)?;
        }
    }
    for (index, field) in profile.fields().iter().enumerate() {
        if profile.form_component(&field.component).is_some() {
            return Err(ConfigError::conflicting_mapping(format!(
                "component \"{}\" is mapped as both a form and a field",
                field.component
            )));
        }
        if profile.fields()[..index]
            .iter()
            .any(|earlier| earlier.component == field.component)
        {
            return Err(ConfigError::conflicting_mapping(format!(
                "component \"{}\" has more than one field mapping",
                field.component
            )));
        }
        let component = require_component(library, &field.component)?;
        if !field.name_from_binding {
            require_prop(component, &field.name_prop)?;
        }
        require_prop(component, &field.value_prop)?;
        if let Some(rules_prop) = &field.rules_prop {
            require_prop(component, rules_prop)?;
        }
        if let Some(options_prop) = &field.options_prop {
            require_prop(component, options_prop)?;
        }
        if let Some(label_prop) = &field.label_prop {
            require_prop(component, label_prop)?;
        }
    }
    for (index, trigger) in profile.triggers().iter().enumerate() {
        if profile.triggers()[..index]
            .iter()
            .any(|earlier| earlier.component == trigger.component)
        {
            return Err(ConfigError::conflicting_mapping(format!(
                "component \"{}\" has more than one trigger-action mapping",
                trigger.component
            )));
        }
        let component = require_component(library, &trigger.component)?;
        require_prop(component, &trigger.prop)?;
    }
    Ok(())
}

fn require_component<'a>(
    library: &'a ValidatedLibrary,
    name: &str,
) -> Result<&'a ValidatedComponent, ConfigError> {
    library
        .component(name)
        .ok_or_else(|| ConfigError::unknown_component(name))
}

fn require_prop(component: &ValidatedComponent, prop: &str) -> Result<(), ConfigError> {
    if component.props.iter().any(|declared| declared.name == prop) {
        Ok(())
    } else {
        Err(ConfigError::unknown_prop(&component.name, prop))
    }
}
