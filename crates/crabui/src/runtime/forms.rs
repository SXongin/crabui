//! Profile-driven form scoping, field descriptors, and field validation.

use std::collections::BTreeMap;

use crate::limits::Limits;
use crate::parser::{ComponentInstance, EvaluatedTree, InstancePath, Node};
use crate::validation::{ValidationResult, ValidationRule, validate_value};
use crate::value::{Object, Value};

use super::persisted::PersistedMessageState;
use super::profile::{FieldComponentProfile, RuntimeProfile};
use super::snapshot::FieldValue;

/// Descriptor for one evaluated field component.
///
/// A field descriptor exposes the field component's deterministic instance
/// path, the field name from the profile-declared name prop (or the bound
/// `$variable` without its leading `$`), the target `$variable` when the value
/// prop is bound, the binding marker, the channel-facing component type string
/// from the runtime profile, and optional label and options metadata captured
/// from the profile-declared metadata props.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FormFieldSpec {
    instance_path: InstancePath,
    name: String,
    target_variable: Option<String>,
    binding: bool,
    component_type: String,
    label: Option<String>,
    options: Option<Value>,
}

impl FormFieldSpec {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        instance_path: InstancePath,
        name: String,
        target_variable: Option<String>,
        binding: bool,
        component_type: String,
        label: Option<String>,
        options: Option<Value>,
    ) -> Self {
        Self {
            instance_path,
            name,
            target_variable,
            binding,
            component_type,
            label,
            options,
        }
    }

    /// Deterministic instance path of the field component.
    pub fn instance_path(&self) -> &InstancePath {
        &self.instance_path
    }

    /// Field name from the profile-declared field name prop.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Bound `$variable` target name including its leading `$`, when the value
    /// prop is a binding.
    pub fn target_variable(&self) -> Option<&str> {
        self.target_variable.as_deref()
    }

    /// Whether the value prop is a two-way `$variable` binding.
    pub fn binding(&self) -> bool {
        self.binding
    }

    /// Whether the value prop is a two-way `$variable` binding.
    ///
    /// Alias for [`FormFieldSpec::binding`].
    pub fn is_binding(&self) -> bool {
        self.binding
    }

    /// Channel-facing component type string from the runtime profile.
    pub fn component_type(&self) -> &str {
        &self.component_type
    }

    /// Channel-facing component type string from the runtime profile.
    ///
    /// Alias for [`FormFieldSpec::component_type`].
    pub fn kind(&self) -> &str {
        &self.component_type
    }

    /// Optional label metadata captured from the profile-declared label prop.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Optional options metadata captured from the profile-declared options
    /// prop.
    ///
    /// Component instances inside the metadata (for example option components)
    /// are represented as ordered objects of their plain prop values.
    pub fn options(&self) -> Option<&Value> {
        self.options.as_ref()
    }
}

/// Descriptor for one evaluated form component and its ordered fields.
///
/// The descriptor exposes the form instance path, the form name from the
/// profile-declared name prop, ordered [`FormFieldSpec`] fields belonging to
/// this form (excluding nested forms), optional title and submit metadata from
/// the profile-declared metadata props, and the profile-declared descriptor
/// action prop metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FormSpec {
    instance_path: InstancePath,
    name: String,
    fields: Vec<FormFieldSpec>,
    title: Option<String>,
    submit: Option<String>,
    action_prop: Option<String>,
    has_action: bool,
}

impl FormSpec {
    pub(crate) fn new(
        instance_path: InstancePath,
        name: String,
        fields: Vec<FormFieldSpec>,
        title: Option<String>,
        submit: Option<String>,
        action_prop: Option<String>,
        has_action: bool,
    ) -> Self {
        Self {
            instance_path,
            name,
            fields,
            title,
            submit,
            action_prop,
            has_action,
        }
    }

    /// Deterministic instance path of the form component.
    pub fn instance_path(&self) -> &InstancePath {
        &self.instance_path
    }

    /// Form name from the profile-declared form name prop.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Ordered field descriptors belonging directly to this form.
    pub fn fields(&self) -> &[FormFieldSpec] {
        &self.fields
    }

    /// Ordered field names belonging directly to this form.
    pub fn field_names(&self) -> impl Iterator<Item = &str> + '_ {
        self.fields.iter().map(FormFieldSpec::name)
    }

    /// Looks up a direct field descriptor by field name.
    pub fn field(&self, name: &str) -> Option<&FormFieldSpec> {
        self.fields.iter().find(|field| field.name == name)
    }

    /// Optional title metadata captured from the profile-declared title prop.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Optional submit label metadata captured from the profile-declared
    /// submit prop.
    pub fn submit(&self) -> Option<&str> {
        self.submit.as_deref()
    }

    /// Profile-declared descriptor action prop, when configured.
    pub fn action_prop(&self) -> Option<&str> {
        self.action_prop.as_deref()
    }

    /// Whether the evaluated form carries a descriptor action expression for
    /// its profile-declared action prop.
    pub fn has_action(&self) -> bool {
        self.has_action
    }
}

/// One structured form-field validation issue.
///
/// Issues carry the field name, the first failing canonical
/// [`ValidationRule`], and a deterministic English message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationIssue {
    field: String,
    rule: ValidationRule,
    message: String,
}

impl ValidationIssue {
    pub(crate) fn new(field: String, rule: ValidationRule) -> Self {
        Self {
            field,
            rule,
            message: rule_message(rule).to_owned(),
        }
    }

    /// Field name that failed validation.
    pub fn field(&self) -> &str {
        &self.field
    }

    /// First failing canonical validation rule.
    pub fn rule(&self) -> ValidationRule {
        self.rule
    }

    /// First failing canonical validation rule name.
    pub fn rule_name(&self) -> &'static str {
        self.rule.name()
    }

    /// Deterministic English validation message.
    pub fn message(&self) -> &str {
        &self.message
    }
}

fn rule_message(rule: ValidationRule) -> &'static str {
    match rule {
        ValidationRule::Required => "field is required",
        ValidationRule::Email => "field must be an email address",
        ValidationRule::Url => "field must be a URL",
        ValidationRule::Numeric => "field must be numeric",
        ValidationRule::MinLength => "field is too short",
        ValidationRule::MaxLength => "field is too long",
        ValidationRule::Min => "field is below the minimum",
        ValidationRule::Max => "field is above the maximum",
        ValidationRule::Pattern => "field does not match the required pattern",
    }
}

/// Persistence key segment for page-level fields outside any form.
pub(crate) const PAGE_SCOPE: &str = "";

#[derive(Debug, Clone)]
pub(crate) struct FieldEntry {
    pub(crate) component_path: InstancePath,
    pub(crate) form: Option<usize>,
    pub(crate) scope_path: String,
    pub(crate) name: String,
    pub(crate) component_type: String,
    pub(crate) binding: bool,
    pub(crate) target_variable: Option<String>,
    label: Option<String>,
    options: Option<Value>,
    rules: Value,
    literal_value: Value,
}

impl FieldEntry {
    pub(crate) fn current_value(&self, persisted: &PersistedMessageState) -> Value {
        if let Some(variable) = &self.target_variable {
            if let Some(value) = persisted.state().get(variable) {
                return value.clone();
            }
        }
        persisted
            .field_value(&self.scope_path, &self.name)
            .cloned()
            .unwrap_or_else(|| self.literal_value.clone())
    }

    fn issue(&self, persisted: &PersistedMessageState, limits: &Limits) -> Option<ValidationIssue> {
        let value = self.current_value(persisted);
        match validate_value(&value, &self.rules, limits) {
            ValidationResult::Pass => None,
            ValidationResult::Fail(rule) => Some(ValidationIssue::new(self.name.clone(), rule)),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct FormEntry {
    pub(crate) instance_path: InstancePath,
    pub(crate) name: Option<String>,
    pub(crate) title: Option<String>,
    pub(crate) submit: Option<String>,
    pub(crate) action_prop: Option<String>,
    pub(crate) has_action: bool,
    pub(crate) field_indices: Vec<usize>,
}

/// One traversal snapshot of form scopes and fields over an evaluated tree.
#[derive(Debug, Clone, Default)]
pub(crate) struct Analysis {
    pub(crate) fields: Vec<FieldEntry>,
    pub(crate) forms: Vec<FormEntry>,
    nearest_form: BTreeMap<InstancePath, Option<usize>>,
}

impl Analysis {
    /// Traverses the evaluated tree with profile-declared form scopes.
    ///
    /// Form/field roles come from the runtime profile (ADR 0005, issue #17),
    /// and fields are stored per nearest form instance path plus field name;
    /// page-level fields share the unnamed page scope.
    pub(crate) fn new(tree: &EvaluatedTree, profile: &RuntimeProfile) -> Self {
        let mut analysis = Self::default();
        if let Some(root) = tree.root() {
            analysis.visit_node(root, None, profile);
        }
        analysis
    }

    fn visit_node(&mut self, node: &Node, current_form: Option<usize>, profile: &RuntimeProfile) {
        match node {
            Node::Component(component) => self.visit_component(component, current_form, profile),
            Node::Array(items) => {
                for item in items {
                    self.visit_node(item, current_form, profile);
                }
            }
            Node::Object(entries) => {
                for (_, value) in entries {
                    self.visit_node(value, current_form, profile);
                }
            }
            Node::Action(action) => {
                for call in action.calls() {
                    for argument in call.args() {
                        self.visit_node(argument, current_form, profile);
                    }
                }
            }
            Node::Value(_) | Node::Binding(_) => {}
        }
    }

    fn visit_component(
        &mut self,
        component: &ComponentInstance,
        current_form: Option<usize>,
        profile: &RuntimeProfile,
    ) {
        if let Some(form_profile) = profile.form_component(component.component()) {
            let form_index = self.forms.len();
            let name = form_name(component, form_profile.name_prop());
            let title = form_profile
                .title_prop()
                .and_then(|prop| string_prop(component, prop));
            let submit = form_profile
                .submit_prop()
                .and_then(|prop| string_prop(component, prop));
            let action_prop = form_profile.action_prop().map(str::to_owned);
            let has_action = action_prop
                .as_deref()
                .and_then(|prop| component.prop(prop))
                .is_some_and(|node| matches!(node, Node::Action(_)));
            self.forms.push(FormEntry {
                instance_path: component.path().clone(),
                name,
                title,
                submit,
                action_prop,
                has_action,
                field_indices: Vec::new(),
            });
            self.nearest_form
                .insert(component.path().clone(), Some(form_index));
            for prop in component.props() {
                self.visit_node(prop.value(), Some(form_index), profile);
            }
            return;
        }
        self.nearest_form
            .insert(component.path().clone(), current_form);
        if let Some(field_profile) = profile.field_component(component.component()) {
            let (binding, target_variable) = if field_profile.bindable() {
                match component.prop(field_profile.value_prop()) {
                    Some(Node::Binding(binding)) => (true, Some(binding.name().to_owned())),
                    _ => (false, None),
                }
            } else {
                (false, None)
            };
            let derived_name = if field_profile.name_from_binding() {
                target_variable
                    .as_deref()
                    .map(|target| target.strip_prefix('$').unwrap_or(target).to_owned())
            } else {
                field_name(component, field_profile).map(str::to_owned)
            };
            if let Some(name) = derived_name {
                let scope_path = current_form
                    .map(|index| self.forms[index].instance_path.as_str().to_owned())
                    .unwrap_or_else(|| PAGE_SCOPE.to_owned());
                let rules = field_profile
                    .rules_prop()
                    .and_then(|prop| component.prop(prop))
                    .and_then(Node::to_plain_value)
                    .unwrap_or(Value::Null);
                let literal_value = if binding {
                    Value::Null
                } else {
                    component
                        .prop(field_profile.value_prop())
                        .and_then(Node::to_plain_value)
                        .unwrap_or(Value::Null)
                };
                let label = field_profile
                    .label_prop()
                    .and_then(|prop| component.prop(prop))
                    .and_then(Node::to_plain_value)
                    .and_then(|value| match value {
                        Value::String(label) => Some(label),
                        _ => None,
                    });
                let options = field_profile
                    .options_prop()
                    .and_then(|prop| component.prop(prop))
                    .and_then(metadata_value);
                let index = self.fields.len();
                self.fields.push(FieldEntry {
                    component_path: component.path().clone(),
                    form: current_form,
                    scope_path,
                    name,
                    component_type: field_profile.component_type().to_owned(),
                    binding,
                    target_variable,
                    label,
                    options,
                    rules,
                    literal_value,
                });
                if let Some(form_index) = current_form {
                    self.forms[form_index].field_indices.push(index);
                }
            }
        }
        for prop in component.props() {
            self.visit_node(prop.value(), current_form, profile);
        }
    }

    pub(crate) fn form_specs(&self) -> Vec<FormSpec> {
        self.forms
            .iter()
            .map(|form| {
                let fields = form
                    .field_indices
                    .iter()
                    .map(|&index| {
                        let field = &self.fields[index];
                        FormFieldSpec::new(
                            field.component_path.clone(),
                            field.name.clone(),
                            field.target_variable.clone(),
                            field.binding,
                            field.component_type.clone(),
                            field.label.clone(),
                            field.options.clone(),
                        )
                    })
                    .collect();
                FormSpec::new(
                    form.instance_path.clone(),
                    form.name.clone().unwrap_or_default(),
                    fields,
                    form.title.clone(),
                    form.submit.clone(),
                    form.action_prop.clone(),
                    form.has_action,
                )
            })
            .collect()
    }

    pub(crate) fn field_values(&self, persisted: &PersistedMessageState) -> Vec<FieldValue> {
        self.fields
            .iter()
            .map(|field| {
                FieldValue::new(
                    field.component_path.clone(),
                    field.name.clone(),
                    field.current_value(persisted),
                    field.component_type.clone(),
                )
            })
            .collect()
    }

    pub(crate) fn field_issues(
        &self,
        persisted: &PersistedMessageState,
        limits: &Limits,
    ) -> Vec<ValidationIssue> {
        self.fields
            .iter()
            .filter_map(|field| field.issue(persisted, limits))
            .collect()
    }

    /// Validates every field belonging to one form with the canonical rule
    /// engine; all form-scoped actions are gated by this check (ADR 0005,
    /// issue #17).
    pub(crate) fn validate_form(
        &self,
        form_index: usize,
        persisted: &PersistedMessageState,
        limits: &Limits,
    ) -> Vec<ValidationIssue> {
        self.forms[form_index]
            .field_indices
            .iter()
            .filter_map(|&index| self.fields[index].issue(persisted, limits))
            .collect()
    }

    pub(crate) fn form_index(&self, path: &InstancePath) -> Option<usize> {
        self.forms
            .iter()
            .position(|form| &form.instance_path == path)
    }

    pub(crate) fn nearest_form_for(&self, component_path: &InstancePath) -> Option<usize> {
        self.nearest_form.get(component_path).copied().flatten()
    }

    pub(crate) fn scope_path_for(&self, component_path: &InstancePath) -> String {
        match self.nearest_form_for(component_path) {
            Some(index) => self.forms[index].instance_path.as_str().to_owned(),
            None => PAGE_SCOPE.to_owned(),
        }
    }

    pub(crate) fn form_event_state(
        &self,
        form_index: usize,
        persisted: &PersistedMessageState,
    ) -> Object {
        let mut state = Object::new();
        for &index in &self.forms[form_index].field_indices {
            let field = &self.fields[index];
            let value = field.current_value(persisted);
            let mut entry = Object::with_capacity(2);
            entry.insert("value", value);
            entry.insert("componentType", Value::String(field.component_type.clone()));
            state.insert(field.name.clone(), Value::Object(entry));
        }
        state
    }

    /// Projects plain page `$variable` state plus page-level field entries.
    ///
    /// Plain page `$variable` state takes precedence over page-level fields:
    /// when a page field name collides with a state key (for example a field
    /// named `"$x"` alongside `$x = "state"`), the field entry is omitted and
    /// the state value is preserved. Non-colliding fields still project in
    /// their `{ value, componentType }` shape.
    pub(crate) fn page_event_state(&self, persisted: &PersistedMessageState) -> Object {
        let mut state = Object::new();
        for (name, value) in persisted.state() {
            state.insert(name.to_owned(), value.clone());
        }
        for field in &self.fields {
            if field.form.is_none() {
                if state.contains_key(&field.name) {
                    continue;
                }
                let value = field.current_value(persisted);
                let mut entry = Object::with_capacity(2);
                entry.insert("value", value);
                entry.insert("componentType", Value::String(field.component_type.clone()));
                state.insert(field.name.clone(), Value::Object(entry));
            }
        }
        state
    }

    pub(crate) fn sync_bound_field_slots(
        &self,
        persisted: &mut PersistedMessageState,
        variable: &str,
        value: &Value,
    ) {
        for field in &self.fields {
            if field.target_variable.as_deref() == Some(variable) {
                persisted.set_field_value(&field.scope_path, &field.name, value.clone());
            }
        }
    }
}

fn form_name(component: &ComponentInstance, name_prop: &str) -> Option<String> {
    string_prop(component, name_prop)
}

fn string_prop(component: &ComponentInstance, prop: &str) -> Option<String> {
    match component.prop(prop) {
        Some(Node::Value(Value::String(value))) => Some(value.clone()),
        _ => None,
    }
}

fn field_name<'a>(
    component: &'a ComponentInstance,
    descriptor: &FieldComponentProfile,
) -> Option<&'a str> {
    match component.prop(descriptor.name_prop()) {
        Some(Node::Value(Value::String(name))) => Some(name.as_str()),
        _ => None,
    }
}

fn metadata_value(node: &Node) -> Option<Value> {
    match node {
        Node::Value(value) => Some(value.clone()),
        Node::Array(items) => items
            .iter()
            .map(metadata_value)
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
        Node::Object(entries) => {
            let mut object = Object::with_capacity(entries.len());
            for (key, value) in entries {
                object.insert(key.clone(), metadata_value(value)?);
            }
            Some(Value::Object(object))
        }
        Node::Component(component) => {
            let mut object = Object::with_capacity(component.props().len());
            for prop in component.props() {
                object.insert(prop.name().to_owned(), metadata_value(prop.value())?);
            }
            Some(Value::Object(object))
        }
        Node::Binding(_) | Node::Action(_) => None,
    }
}
