# Feishu channel runtime, callback normalization, and host boundary

`crabui-channel-feishu` is a payload compiler and interaction normalizer, not
a transport or store. It owns the Feishu OpenUI library and runtime profile,
compiles evaluated snapshots into one Card JSON 2.0 document, decodes
`card.action.trigger` callbacks, and re-renders deterministically through the
core `FeishuSession`. The host owns every Feishu API call, callback ack,
message/session storage, debounce/refresh timers, tool execution, user-facing
error copy, and model conversation formatting.

## Library and prompt

`feishu_library() -> LibrarySpec` adopts the first-party reference fork's
component vocabulary, positional prop order/schemas, and model-facing
descriptions: `Root` plus `Header`, `Section`, `Markdown`, `Context`, `Field`,
`Fields`, `Divider`, `Quote`, `Code`, `List`, `Table`, `Image`, `Chart`,
`Option`, `TextInput`, `TextArea`, `NumberInput`, `Select`, `DatePicker`,
`Button`, `LinkButton`, `Actions`, and `Form`. This is re-expressed in Rust
from the first-party `SXongin/openui` branch under ADR 0002's sourcing rules.
`feishu_system_prompt(&PromptOptions) -> String` delegates to core
`generate_system_prompt` with the Feishu library and adds the card-wide rules
(one card and one `Header`, inline forms, at most 5 Tables and 5 Charts, at
most 200 elements, `Image` renders as a link; when tools are supplied, the two
reference tool rules about using exact Query output field names and making a
`Select` option value the id that feeds a Mutation), composing with the host's
`PromptOptions` tools/additional rules. This requires core `PromptOptions` to
expose an append-only extra-rules input (or an equivalent core-supported
extension point); the channel appends its fixed rules without discarding host
options.

The Feishu `RuntimeProfile` maps `Form` (`fields` field list, `action` action
prop, title/submit metadata) as the form component and `TextInput`, `TextArea`,
`NumberInput`, `Select`, and `DatePicker` as field components with reactive
target prop `value`. A field's identity is the bound `$variable` without the
leading `$` (also its Feishu `name`), its target is the full `$variable`, its
label comes from `label` (or `name` for `Select`, falling back to the target),
and its component type is `text`, `textarea`, `number`, `select`, or `date`.
`Select` captures its options into `FormSpec`. v0.1 adds no validation-rule
props beyond the reference vocabulary.

## Callback decoding

`decode_card_action(payload: &serde_json::Value, forms: &[FormSpec]) ->
Result<Interaction, CallbackError>` accepts a full callback envelope,
`{event: {action}}`, or top-level `{action}`, preferring `event.action` and
tolerating unknown extra fields. It returns `Err(CallbackError)` (hand-written
`Display`/`Error`, deterministic messages) for non-object payloads, missing or
non-object `action`, unrecognized action shapes, missing `actionId`, or an
`actionId` that does not parse as an `InstancePath`.

- **Button**: `actionId` comes from `action.value` (string or `{actionId}`).
- **Standalone select**: `action.option` supplies the string value.
- **Standalone input**: `action.input_value` supplies the value; when
  `action.value.kind == "number"` it is coerced with the reference number
  syntax (trimmed; optional sign; plain, decimal, or leading-dot; optional
  comma thousands groups; no exponent). Unparseable standalone numeric input
  remains the raw string; non-finite overflow counts as unparseable.
- **Form submit**: decoded only when `action.form_value` is an object;
  `form_value` present but not an object is malformed. The form id comes from
  `action.value.actionId`, falling back to `action.name`; a missing form id or
  unparseable id is an error. `Interaction.patch` is keyed by field names
  without `$` (matching core `SubmitForm` and `FormFieldSpec.name`), not
  `$variable` names. When a `FormSpec` matches the form id, the decoder
  coerces numeric fields using its field kinds, drops invalid/non-finite
  numeric values (keeping the current value), drops unknown keys, and converts
  remaining JSON values to `Value`. When no `FormSpec` matches, field-name
  keys pass through with no numeric coercion. Absent `form_value` never
  fabricates a patch.

## Rendering and limits

The renderer emits `{schema: "2.0", config: {update_multi: true}, header?,
body: {elements}}` using the reference component mapping: first `Header`
becomes `header.title` (`plain_text`, template `blue`), `Fields` truncates to
5 items, `Table` clamps `page_size` to `1..=10`, `Chart` emits a native VChart
spec for `bar`/`line`/`area`/`pie`, buttons/selects/inputs use callback
behaviors, form container names are `f_<form_id>`, submit button names are the
form id with `{actionId: form_id}`, and field names are the bound variable
without `$`. Body elements are capped at 200; IDs for `element_id` are stable
deterministic encodings of the `InstancePath` shortened to ≤20 characters with
collision avoidance, while callbacks carry the full `InstancePath` string.
Fallback notification text is derived from the header or first text, sanitized
and truncated to 200 characters; an empty body becomes a single `…` markdown
element. The opaque `FeishuCard` exposes `fallback_text() -> &str` so hosts can
read the fallback without adding a `RenderResult` field or changing the card
envelope. The channel never emits hardcoded English error copy; failures stay
in `RenderResult.diagnostics` and the host owns user-facing messages. The
reference's non-error UI fallback labels (`Submit`, `Select`, `Pick a date`,
`Value`, `Enter a value`, `image`, `Column N`) stay part of the exact mapping
when the model omits an optional label.

Before finalizing, the renderer checks that generated Feishu `name` values are
globally unique (the same `$variable` reused by multiple fields/forms or a
component `InstancePath` equal to a field name/form id is a collision). A
collision does not emit an invalid card: the renderer returns the neutral `…`
fallback card and appends a `render-error` diagnostic (severity omitted per
ADR 0007) to that `RenderResult`. Normal renders keep the reference naming
scheme.

`validate_feishu(&FeishuCard) -> Result<(), ValidationErrors>` is a separate
structural validator: `schema == "2.0"`; valid `config`/`header`/`body` shapes
with `config.update_multi == true` when present and `streaming_mode: true`
rejected; allowed element-tag whitelist (`markdown`, `div`, `hr`,
`column_set`, `column`, `table`, `chart`, `form`, `input`, `select_static`,
`date_picker`, `button`; `plain_text` only in text objects); globally unique
non-empty names; forms only at top level with container name `f_<form_id>`,
exactly one submit button whose name/actionId is `<form_id>` with
`form_action_type == "submit"`, field children only input/select/date-picker
tags, and no nested forms/tables/charts; ≤200 body elements, ≤5 tables, ≤5
charts; table `page_size` `1..=10` with consistent columns/rows; chart spec
type in `bar`/`line`/`area`/`pie`; non-empty unique `element_id`s ≤20
characters; compact serialized UTF-8 JSON ≤30,000 bytes. `ValidationErrors`
holds deterministic ordered `ValidationIssue { path, rule, message }` entries
and hand-implements `Display`/`Error`.

## Sessions, streaming, and host boundary

`FeishuChannel::new(FeishuConfig)` validates the fixed library/profile and
owns a core `Runtime`. `FeishuSession` is the only render path:
`open_streaming`, `push_source`, `finish_source`, `replace_source`, and
`open_ready(&MessageRecord)`. `RenderResult` carries the card, updated
`MessageRecord`, typed host effects/events, full snapshot diagnostics, and
`FormSpec`s; action maps and charts remain private.

Streaming is the preview contract: every `push_source` returns a
`RenderResult` from the core Streaming snapshot (pending tail implicitly
closed, pending diagnostics suppressed, no tool calls, empty effects/events,
interactions rejected), without cutting at the last newline. The host owns
debounce (~500 ms), may skip unchanged cards, and delivers the final card from
`finish_source` (Ready mode). The crate provides no async/timer
`create_card_preview` helper.

`apply_interaction(Interaction)` routes by normalized payload: `patch` present
=> `SubmitForm` (action id must resolve to a served form instance path; patch
keys are field names); else `value` present => `FieldChange` (component path
and value required); else `TriggerAction`. `apply_action(&str)` and
`submit_form(&str, Object)` are direct sugar. A payload containing both value
and patch, a missing/unparseable action id or form path, or a missing
`FieldChange` value returns the unchanged rendered card with a one-shot
`runtime-error` diagnostic appended to that `RenderResult` (not stored in the
snapshot or record) using a small public core `Diagnostic` constructor for
channel use. Unknown parseable targets delegate to core's diagnostic no-op.

The host keeps live `FeishuSession`s in memory per message and persists only
`MessageRecord {source, state}`; no store trait or cache lives in the crate.
Callbacks are decoded and applied synchronously before the Feishu 3-second ack;
the host then executes emitted `HostEffect` tool requests, returns outcomes via
`Command::ResolveTool`, owns refresh timers/refresh schedules, patches or
replaces the card, formats `HostEvent`s for the model, and owns all delivery
and retry behavior. Reopening from a stored record starts a fresh session and
re-issues queries.

## Intentional deviations

Tracked in [issue #17](https://github.com/SXongin/crabui/issues/17): strict
`CallbackError` instead of the TS decoder's lenient empty interaction;
field-name `SubmitForm` patches filtered by `FormSpec` instead of
`$variable`-keyed patches merged into `$state`; session-driven implicit-closing
streaming previews with host-owned debounce instead of a last-newline cut and
async timer helper; silent deterministic render caps with a neutral `…`
placeholder instead of hardcoded error copy; collision detection returning the
neutral fallback card with `render-error` instead of emitting duplicate names;
and the full structural validator beyond the reference prototype's tests.
