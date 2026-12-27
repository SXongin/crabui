//! The Feishu runtime profile mapping library components to core roles.

use crabui::{FieldComponentProfile, FormComponentProfile, RuntimeProfile};

/// Returns the Feishu [`RuntimeProfile`].
///
/// The profile maps `Form` to the core form role with `action` as its
/// descriptor action prop and `title`/`submit` as its title and submit label
/// metadata. The five bindable field components map to the reference component
/// types: `TextInput` (`text`), `TextArea` (`textarea`), `NumberInput`
/// (`number`), `Select` (`select`), and `DatePicker` (`date`). Each field
/// derives its name from its bound `$variable` without the leading `$`, with
/// `value` as the reactive prop, no validation-rule prop, `label` as its label
/// prop (or `name` for `Select`), and `options` as the selectable options
/// metadata for `Select`. `Button` maps its `action` prop as a trigger action.
pub fn feishu_profile() -> RuntimeProfile {
    RuntimeProfile::new()
        .with_trigger_action("Button", "action")
        .with_form(
            FormComponentProfile::new("Form", "title")
                .with_action_prop("action")
                .with_title_prop("title")
                .with_submit_prop("submit"),
        )
        .with_field(
            FieldComponentProfile::from_binding("TextInput", "value", "text")
                .with_label_prop("label"),
        )
        .with_field(
            FieldComponentProfile::from_binding("TextArea", "value", "textarea")
                .with_label_prop("label"),
        )
        .with_field(
            FieldComponentProfile::from_binding("NumberInput", "value", "number")
                .with_label_prop("label"),
        )
        .with_field(
            FieldComponentProfile::from_binding("Select", "value", "select")
                .with_label_prop("name")
                .with_options_prop("options"),
        )
        .with_field(
            FieldComponentProfile::from_binding("DatePicker", "value", "date")
                .with_label_prop("label"),
        )
}
