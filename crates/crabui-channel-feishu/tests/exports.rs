//! Compile-time audit of the channel crate's public surface and re-exports.
//!
//! Every core type appearing in a public channel signature or field is
//! imported from the `crabui_channel_feishu` crate root, proving a host needs
//! only that crate to type channel APIs.

use crabui_channel_feishu::{
    ActionCall, Binding, CallbackError, Command, ComponentInstance, ConfigError, CustomFunction,
    CustomFunctionError, CustomFunctions, Diagnostic, DiagnosticSource, EvaluatedAction,
    EvaluatedProp, EvaluatedTree, FeishuCard, FeishuChannel, FeishuConfig, FeishuSession,
    FieldComponentProfile, FieldValue, FormComponentProfile, FormFieldSpec, FormSpec,
    FormValidationIssue, HostEffect, HostEvent, HostEventKind, InstancePath, Interaction,
    LibrarySpec, Limits, MessageRecord, MutationError, MutationState, MutationStatus, Node, Number,
    Object, PersistedMessageState, ProgramSnapshot, PromptOptions, QueryStatus, RefreshSchedule,
    RenderResult, RequestId, Runtime, RuntimeConfig, RuntimeMode, RuntimeOutcome, RuntimeProfile,
    RuntimeSnapshot, Span, ToolCatalog, ToolDescriptor, ToolError, ToolKind, ToolOutcome,
    ToolRequest, TriggerActionProfile, ValidatedLibrary, ValidationErrors, ValidationIssue, Value,
    decode_card_action, feishu_library, feishu_profile, feishu_system_prompt, validate_feishu,
};

fn assert_send_sync<T: Send + Sync>() {}
fn assert_clone<T: Clone>() {}
fn assert_debug<T: std::fmt::Debug>() {}
fn assert_error<T: std::error::Error>() {}
fn assert_serialize<T: serde::Serialize>() {}

fn config_fields(config: FeishuConfig) -> (ToolCatalog, CustomFunctions, Limits) {
    (config.tools, config.custom_functions, config.limits)
}

fn record_fields(record: MessageRecord) -> (String, PersistedMessageState) {
    (record.source, record.state)
}

fn interaction_fields(interaction: Interaction) -> (Option<String>, Option<Value>, Option<Object>) {
    (interaction.action_id, interaction.value, interaction.patch)
}

fn render_result_fields(
    result: RenderResult,
) -> (
    FeishuCard,
    MessageRecord,
    Vec<HostEffect>,
    Vec<HostEvent>,
    Vec<Diagnostic>,
    Vec<FormSpec>,
) {
    (
        result.card,
        result.record,
        result.effects,
        result.events,
        result.diagnostics,
        result.forms,
    )
}

#[test]
fn channel_root_reexports_every_public_signature_and_field_type() {
    // Channel entry points and types.
    let _: fn() -> LibrarySpec = feishu_library;
    let _: fn() -> RuntimeProfile = feishu_profile;
    let _: fn(&PromptOptions) -> String = feishu_system_prompt;
    let _: fn(FeishuConfig) -> Result<FeishuChannel, ConfigError> = FeishuChannel::new;
    let _: fn(&FeishuChannel) -> (FeishuSession, RenderResult) = FeishuChannel::open_streaming;
    let _: fn(&FeishuChannel, &MessageRecord) -> (FeishuSession, RenderResult) =
        FeishuChannel::open_ready;
    let _: for<'a> fn(&'a mut FeishuSession, &str) -> RenderResult = FeishuSession::push_source;
    let _: fn(&mut FeishuSession) -> RenderResult = FeishuSession::finish_source;
    let _: for<'a> fn(&'a mut FeishuSession, &str) -> RenderResult = FeishuSession::replace_source;
    let _: fn(&mut FeishuSession, Interaction) -> RenderResult = FeishuSession::apply_interaction;
    let _: for<'a> fn(&'a mut FeishuSession, &str) -> RenderResult = FeishuSession::apply_action;
    let _: for<'a> fn(&'a mut FeishuSession, &str, Object) -> RenderResult =
        FeishuSession::submit_form;
    let _: fn(&mut FeishuSession, Command) -> RenderResult = FeishuSession::dispatch_command;
    let _: for<'a> fn(&'a FeishuSession) -> &'a RuntimeSnapshot = FeishuSession::snapshot;
    let _: fn(&FeishuSession) -> MessageRecord = FeishuSession::record;

    let _: fn(Interaction) -> Interaction = std::convert::identity;
    let _ = MessageRecord::new("source");
    let record = MessageRecord::new("source");
    let _ = record_fields(record);
    let _ = config_fields(FeishuConfig::default());
    let _ = interaction_fields(Interaction::default());

    // Cards, decoding, and validation.
    let _: fn(&serde_json::Value, &[FormSpec]) -> Result<Interaction, CallbackError> =
        decode_card_action;
    let _: fn(&FeishuCard) -> Result<(), ValidationErrors> = validate_feishu;
    let _: fn(serde_json::Value) -> FeishuCard = FeishuCard::from_json;
    let _: for<'a> fn(&'a FeishuCard) -> &'a serde_json::Value = FeishuCard::as_json;
    let _: fn(FeishuCard) -> serde_json::Value = FeishuCard::into_json;
    let _: for<'a> fn(&'a FeishuCard) -> &'a str = FeishuCard::fallback_text;
    let _: for<'a> fn(&'a CallbackError) -> &'a str = CallbackError::code;
    let _: for<'a> fn(&'a CallbackError) -> &'a str = CallbackError::message;
    let _: for<'a> fn(&'a ValidationErrors) -> &'a [ValidationIssue] = ValidationErrors::issues;
    let _: for<'a> fn(&'a ValidationErrors) -> std::slice::Iter<'a, ValidationIssue> =
        ValidationErrors::iter;
    let _: fn(&ValidationErrors) -> usize = ValidationErrors::len;
    let _: fn(&ValidationErrors) -> bool = ValidationErrors::is_empty;
    let _: for<'a> fn(&'a ValidationIssue) -> &'a str = ValidationIssue::path;
    let _: for<'a> fn(&'a ValidationIssue) -> &'a str = ValidationIssue::rule;
    let _: for<'a> fn(&'a ValidationIssue) -> &'a str = ValidationIssue::message;

    // Re-exported core vocabulary used by the public signatures/fields or
    // directly named by channel hosts.
    let _: Option<ActionCall> = None;
    let _: Option<Binding> = None;
    let _: Option<ComponentInstance> = None;
    let _: Option<CustomFunctionError> = None;
    let _: Option<DiagnosticSource> = None;
    let _: Option<EvaluatedAction> = None;
    let _: Option<EvaluatedProp> = None;
    let _: Option<EvaluatedTree> = None;
    let _: Option<FieldComponentProfile> = None;
    let _: Option<FieldValue> = None;
    let _: Option<FormComponentProfile> = None;
    let _: Option<FormFieldSpec> = None;
    let _: Option<FormValidationIssue> = None;
    let _: Option<HostEventKind> = None;
    let _: Option<InstancePath> = None;
    let _: Option<MutationError> = None;
    let _: Option<MutationState> = None;
    let _: Option<MutationStatus> = None;
    let _: Option<Node> = None;
    let _: Option<Number> = None;
    let _: Option<ProgramSnapshot> = None;
    let _: Option<QueryStatus> = None;
    let _: Option<RefreshSchedule> = None;
    let _: Option<RequestId> = None;
    let _: Option<Runtime> = None;
    let _: Option<RuntimeConfig> = None;
    let _: Option<RuntimeMode> = None;
    let _: Option<RuntimeOutcome> = None;
    let _: Option<Span> = None;
    let _: Option<ToolDescriptor> = None;
    let _: Option<ToolError> = None;
    let _: Option<ToolKind> = None;
    let _: Option<ToolOutcome> = None;
    let _: Option<ToolRequest> = None;
    let _: Option<TriggerActionProfile> = None;
    let _: Option<ValidatedLibrary> = None;
    let _: Option<Box<dyn CustomFunction + Send + Sync>> = None;

    // Public field projection helper is itself type-checked.
    let _ = render_result_fields;
}

#[test]
fn channel_public_types_satisfy_expected_trait_bounds() {
    assert_send_sync::<FeishuChannel>();
    assert_clone::<FeishuChannel>();
    assert_debug::<FeishuChannel>();
    assert_clone::<Interaction>();
    assert_debug::<Interaction>();
    assert_clone::<RenderResult>();
    assert_debug::<RenderResult>();
    assert_clone::<FeishuCard>();
    assert_debug::<FeishuCard>();
    assert_serialize::<FeishuCard>();
    assert_clone::<MessageRecord>();
    assert_debug::<MessageRecord>();
    assert_serialize::<MessageRecord>();
    assert_clone::<CallbackError>();
    assert_debug::<CallbackError>();
    assert_error::<CallbackError>();
    assert_clone::<ValidationErrors>();
    assert_debug::<ValidationErrors>();
    assert_error::<ValidationErrors>();
    assert_clone::<ValidationIssue>();
    assert_debug::<ValidationIssue>();
    assert_clone::<ToolDescriptor>();
    assert_clone::<Value>();
    assert_clone::<Object>();
    assert_clone::<FormSpec>();
    assert_clone::<PersistedMessageState>();
    assert_clone::<Diagnostic>();

    assert_eq!(crabui_channel_feishu::VERSION, env!("CARGO_PKG_VERSION"));
}
