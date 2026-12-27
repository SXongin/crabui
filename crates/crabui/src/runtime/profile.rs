//! Channel-supplied runtime profile descriptors.
//!
//! A [`RuntimeProfile`] maps library component names to form and field roles
//! and declares which component prop triggers an action. Core code contains no
//! hardcoded component vocabulary: channels construct a profile for their
//! library, while [`RuntimeProfile::reference()`] provides the fixture
//! conformance profile.

/// Descriptor for a library component that opens a form scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormComponentProfile {
    /// Library component name, for example `Form`.
    pub component: String,
    /// Prop holding the form name.
    pub name_prop: String,
    /// Optional prop holding the form descriptor's action plan.
    pub action_prop: Option<String>,
    /// Optional prop holding the form descriptor's title metadata.
    pub title_prop: Option<String>,
    /// Optional prop holding the form descriptor's submit label metadata.
    pub submit_prop: Option<String>,
}

impl FormComponentProfile {
    /// Creates a form component descriptor with no descriptor action prop.
    pub fn new(component: impl Into<String>, name_prop: impl Into<String>) -> Self {
        Self {
            component: component.into(),
            name_prop: name_prop.into(),
            action_prop: None,
            title_prop: None,
            submit_prop: None,
        }
    }

    /// Attaches the optional form descriptor action prop.
    #[must_use]
    pub fn with_action_prop(mut self, action_prop: impl Into<String>) -> Self {
        self.action_prop = Some(action_prop.into());
        self
    }

    /// Attaches the optional form descriptor title prop.
    #[must_use]
    pub fn with_title_prop(mut self, title_prop: impl Into<String>) -> Self {
        self.title_prop = Some(title_prop.into());
        self
    }

    /// Attaches the optional form descriptor submit label prop.
    #[must_use]
    pub fn with_submit_prop(mut self, submit_prop: impl Into<String>) -> Self {
        self.submit_prop = Some(submit_prop.into());
        self
    }

    /// Library component name.
    pub fn component(&self) -> &str {
        &self.component
    }

    /// Prop holding the form name.
    pub fn name_prop(&self) -> &str {
        &self.name_prop
    }

    /// Optional prop holding the form descriptor's action plan.
    pub fn action_prop(&self) -> Option<&str> {
        self.action_prop.as_deref()
    }

    /// Optional prop holding the form descriptor's title metadata.
    pub fn title_prop(&self) -> Option<&str> {
        self.title_prop.as_deref()
    }

    /// Optional prop holding the form descriptor's submit label metadata.
    pub fn submit_prop(&self) -> Option<&str> {
        self.submit_prop.as_deref()
    }
}

/// Descriptor for a library component that stores a field value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldComponentProfile {
    /// Library component name, for example `Input`.
    pub component: String,
    /// Prop holding the field name.
    pub name_prop: String,
    /// Prop holding the field value; two-way bound when [`Self::bindable`] is
    /// `true`.
    pub value_prop: String,
    /// Channel-facing component type string, for example `input`.
    pub component_type: String,
    /// Whether the value prop participates in two-way `$variable` binding.
    pub bindable: bool,
    /// Optional prop holding the validation rules object.
    pub rules_prop: Option<String>,
    /// Optional prop holding selectable options metadata.
    pub options_prop: Option<String>,
    /// Optional prop holding a field label.
    pub label_prop: Option<String>,
    /// Whether the field name is derived from the bound value `$variable`
    /// instead of [`Self::name_prop`].
    pub name_from_binding: bool,
}

impl FieldComponentProfile {
    /// Creates a bindable field component descriptor.
    pub fn new(
        component: impl Into<String>,
        name_prop: impl Into<String>,
        value_prop: impl Into<String>,
        component_type: impl Into<String>,
    ) -> Self {
        Self {
            component: component.into(),
            name_prop: name_prop.into(),
            value_prop: value_prop.into(),
            component_type: component_type.into(),
            bindable: true,
            rules_prop: None,
            options_prop: None,
            label_prop: None,
            name_from_binding: false,
        }
    }

    /// Creates a bindable field descriptor whose field name comes from the
    /// bound value `$variable` with its leading `$` stripped.
    ///
    /// The descriptor's [`Self::name_prop`] is empty and ignored; configuration
    /// validation checks [`Self::value_prop`] and any optional metadata props
    /// instead.
    pub fn from_binding(
        component: impl Into<String>,
        value_prop: impl Into<String>,
        component_type: impl Into<String>,
    ) -> Self {
        let mut profile = Self::new(component, String::new(), value_prop, component_type);
        profile.name_from_binding = true;
        profile
    }

    /// Sets whether the field name is derived from the bound value
    /// `$variable`.
    #[must_use]
    pub fn with_name_from_binding(mut self, name_from_binding: bool) -> Self {
        self.name_from_binding = name_from_binding;
        self
    }

    /// Sets whether the value prop is a two-way binding.
    #[must_use]
    pub fn with_bindable(mut self, bindable: bool) -> Self {
        self.bindable = bindable;
        self
    }

    /// Attaches the validation-rules prop.
    #[must_use]
    pub fn with_rules_prop(mut self, rules_prop: impl Into<String>) -> Self {
        self.rules_prop = Some(rules_prop.into());
        self
    }

    /// Attaches the validation-rules prop.
    ///
    /// Alias for [`FieldComponentProfile::with_rules_prop`].
    #[must_use]
    pub fn with_validation_prop(self, rules_prop: impl Into<String>) -> Self {
        self.with_rules_prop(rules_prop)
    }

    /// Attaches the options metadata prop.
    #[must_use]
    pub fn with_options_prop(mut self, options_prop: impl Into<String>) -> Self {
        self.options_prop = Some(options_prop.into());
        self
    }

    /// Attaches the label prop.
    #[must_use]
    pub fn with_label_prop(mut self, label_prop: impl Into<String>) -> Self {
        self.label_prop = Some(label_prop.into());
        self
    }

    /// Library component name.
    pub fn component(&self) -> &str {
        &self.component
    }

    /// Prop holding the field name.
    pub fn name_prop(&self) -> &str {
        &self.name_prop
    }

    /// Prop holding the field value.
    pub fn value_prop(&self) -> &str {
        &self.value_prop
    }

    /// Channel-facing component type string.
    pub fn component_type(&self) -> &str {
        &self.component_type
    }

    /// Whether the value prop is a two-way binding.
    pub fn bindable(&self) -> bool {
        self.bindable
    }

    /// Whether the value prop is a two-way binding.
    ///
    /// Alias for [`FieldComponentProfile::bindable`].
    pub fn is_bindable(&self) -> bool {
        self.bindable
    }

    /// Whether the value prop is a two-way binding.
    ///
    /// Alias for [`FieldComponentProfile::bindable`].
    pub fn binding(&self) -> bool {
        self.bindable
    }

    /// Optional validation-rules prop.
    pub fn rules_prop(&self) -> Option<&str> {
        self.rules_prop.as_deref()
    }

    /// Optional options metadata prop.
    pub fn options_prop(&self) -> Option<&str> {
        self.options_prop.as_deref()
    }

    /// Optional label prop.
    pub fn label_prop(&self) -> Option<&str> {
        self.label_prop.as_deref()
    }

    /// Whether the field name is derived from the bound value `$variable`.
    pub fn name_from_binding(&self) -> bool {
        self.name_from_binding
    }
}

/// Descriptor for a component prop that triggers an action plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerActionProfile {
    /// Library component name, for example `Button`.
    pub component: String,
    /// Prop holding the action expression.
    pub prop: String,
}

impl TriggerActionProfile {
    /// Creates a trigger-action descriptor.
    pub fn new(component: impl Into<String>, prop: impl Into<String>) -> Self {
        Self {
            component: component.into(),
            prop: prop.into(),
        }
    }

    /// Library component name.
    pub fn component(&self) -> &str {
        &self.component
    }

    /// Prop holding the action expression.
    pub fn prop(&self) -> &str {
        &self.prop
    }

    /// Prop holding the action expression.
    ///
    /// Alias for [`TriggerActionProfile::prop`].
    pub fn action_prop(&self) -> &str {
        &self.prop
    }
}

/// Descriptor profile mapping library components to runtime form/field/action
/// roles.
///
/// The default profile is neutral: it declares no form components, field
/// components, or trigger props. Channels construct and supply their own
/// profiles; [`RuntimeProfile::reference()`] returns the conformance profile
/// for the vendored fixture library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeProfile {
    forms: Vec<FormComponentProfile>,
    fields: Vec<FieldComponentProfile>,
    triggers: Vec<TriggerActionProfile>,
}

impl RuntimeProfile {
    /// Creates an empty neutral profile.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the reference profile for the vendored fixture library.
    ///
    /// It maps `Form` as a form component with name prop `name`, `Input` as a
    /// bindable `input` field with value prop `value` and validation rules prop
    /// `rules`, and `Button.action` as the trigger action prop.
    pub fn reference() -> Self {
        Self::new()
            .with_form_component("Form", "name")
            .with_field(
                FieldComponentProfile::new("Input", "name", "value", "input")
                    .with_rules_prop("rules"),
            )
            .with_trigger_action("Button", "action")
    }

    /// Adds a form component descriptor.
    #[must_use]
    pub fn with_form(mut self, form: FormComponentProfile) -> Self {
        self.forms.push(form);
        self
    }

    /// Adds a form component descriptor with a name prop and no descriptor
    /// action prop.
    #[must_use]
    pub fn with_form_component(
        self,
        component: impl Into<String>,
        name_prop: impl Into<String>,
    ) -> Self {
        self.with_form(FormComponentProfile::new(component, name_prop))
    }

    /// Adds a form component descriptor with a descriptor action prop.
    #[must_use]
    pub fn with_form_component_action(
        self,
        component: impl Into<String>,
        name_prop: impl Into<String>,
        action_prop: impl Into<String>,
    ) -> Self {
        self.with_form(
            FormComponentProfile::new(component, name_prop).with_action_prop(action_prop),
        )
    }

    /// Adds a field component descriptor.
    #[must_use]
    pub fn with_field(mut self, field: FieldComponentProfile) -> Self {
        self.fields.push(field);
        self
    }

    /// Adds a bindable field component descriptor without optional metadata.
    #[must_use]
    pub fn with_field_component(
        self,
        component: impl Into<String>,
        name_prop: impl Into<String>,
        value_prop: impl Into<String>,
        component_type: impl Into<String>,
    ) -> Self {
        self.with_field(FieldComponentProfile::new(
            component,
            name_prop,
            value_prop,
            component_type,
        ))
    }

    /// Adds a trigger-action descriptor.
    #[must_use]
    pub fn with_trigger(mut self, trigger: TriggerActionProfile) -> Self {
        self.triggers.push(trigger);
        self
    }

    /// Adds a trigger-action descriptor.
    #[must_use]
    pub fn with_trigger_action(
        self,
        component: impl Into<String>,
        prop: impl Into<String>,
    ) -> Self {
        self.with_trigger(TriggerActionProfile::new(component, prop))
    }

    /// Appends a form component descriptor in place.
    pub fn add_form(&mut self, form: FormComponentProfile) {
        self.forms.push(form);
    }

    /// Appends a field component descriptor in place.
    pub fn add_field(&mut self, field: FieldComponentProfile) {
        self.fields.push(field);
    }

    /// Appends a trigger-action descriptor in place.
    pub fn add_trigger(&mut self, trigger: TriggerActionProfile) {
        self.triggers.push(trigger);
    }

    /// Form component descriptors in declaration order.
    pub fn forms(&self) -> &[FormComponentProfile] {
        &self.forms
    }

    /// Field component descriptors in declaration order.
    pub fn fields(&self) -> &[FieldComponentProfile] {
        &self.fields
    }

    /// Trigger-action descriptors in declaration order.
    pub fn triggers(&self) -> &[TriggerActionProfile] {
        &self.triggers
    }

    /// Looks up a form component descriptor by library component name.
    pub fn form_component(&self, component: &str) -> Option<&FormComponentProfile> {
        self.forms.iter().find(|form| form.component == component)
    }

    /// Looks up a field component descriptor by library component name.
    pub fn field_component(&self, component: &str) -> Option<&FieldComponentProfile> {
        self.fields
            .iter()
            .find(|field| field.component == component)
    }

    /// Looks up a form component descriptor by library component name.
    ///
    /// Alias for [`RuntimeProfile::form_component`].
    pub fn form(&self, component: &str) -> Option<&FormComponentProfile> {
        self.form_component(component)
    }

    /// Looks up a field component descriptor by library component name.
    ///
    /// Alias for [`RuntimeProfile::field_component`].
    pub fn field(&self, component: &str) -> Option<&FieldComponentProfile> {
        self.field_component(component)
    }

    /// Looks up the trigger action prop for a library component name.
    pub fn trigger_action(&self, component: &str) -> Option<&str> {
        self.triggers
            .iter()
            .find(|trigger| trigger.component == component)
            .map(|trigger| trigger.prop.as_str())
    }

    /// Looks up the trigger action prop for a library component name.
    ///
    /// Alias for [`RuntimeProfile::trigger_action`].
    pub fn trigger_prop(&self, component: &str) -> Option<&str> {
        self.trigger_action(component)
    }

    /// Looks up the trigger-action descriptor for a library component name.
    pub fn trigger(&self, component: &str) -> Option<&TriggerActionProfile> {
        self.triggers
            .iter()
            .find(|trigger| trigger.component == component)
    }
}
