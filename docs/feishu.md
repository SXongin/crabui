# Feishu (Lark) Channel — Notes & Contract

This document records what the Feishu/Lark channel must do. It is derived from
the reference prototype on `SXongin/openui` branch `feat/channels-feishu`
(MIT) and upstream issue [`thesysdev/openui#1951`](https://github.com/thesysdev/openui/issues/1951).
CrabUI reimplements it in Rust; no Node/TS runtime dependency.

## Positioning

The crate is a **payload compiler + interaction normalizer**, not a transport.
The host (cola or another app) owns:

- Feishu open API calls (`im/v1/messages`, CardKit, etc.), app credentials,
  tenant tokens, long-connection event handling;
- message/card storage, callback ack (within 3 seconds), and retries;
- delivering/editing/updating cards.

The crate compiles OpenUI Lang to one **Card JSON 2.0** document, normalizes
callbacks, and deterministically re-renders after an interaction.

## Card envelope

```json
{
  "schema": "2.0",
  "config": { "update_multi": true },
  "header": { "title": { "tag": "plain_text", "content": "..." }, "template": "blue" },
  "body": { "elements": [] }
}
```

Sent with `msg_type: "interactive"`. Header comes from the single `Header`
component; body is the ordered list of rendered elements. Fallback text is
derived from the header/first text for notifications.

## Component mapping (initial vocabulary)

Reference implementation vocabulary (keep this shape unless spec requires
otherwise):

| OpenUI component | Feishu Card JSON 2.0 |
| --- | --- |
| `Root([...])` | root of `body.elements` |
| `Header(text)` | card `header.title` (`plain_text`), `template: "blue"` (once, at top) |
| `Section(text)` / `Markdown(text)` | `markdown` |
| `Context(text)` | `div` with `plain_text` (`text_size: "notation"`, `text_color: "grey"`) |
| `Field(label, value)` / `Fields([...])` | `column_set` with markdown columns (max 5 items) |
| `Divider()` | `hr` |
| `Quote(text)` | `markdown` prefixed `> ` |
| `Code(text, language?)` | fenced `markdown` code block |
| `List(items, ordered?)` | `markdown` bullet/numbered list |
| `Table(headers, rows)` | native `table` element (text columns; truncate/label caps per Feishu docs) |
| `Chart(type, labels, values, title?, series?, …)` | native `chart` element with a minimal VChart spec (`bar` / `line` / `area` / `pie`) |
| `Image(url, alt?)` | markdown link (native `img` needs an uploaded `img_key`; arbitrary URLs are links) |
| `Actions([...])` | `column_set` (flow) of buttons; keep ≤ 6 |
| `Button(label, action?, style?)` | `button` with `behaviors: [{ type: "callback", value: { actionId } }]`; style `primary`/`danger`/default |
| `LinkButton(label, url)` | `button` with `behaviors: [{ type: "open_url", default_url }]` |
| `Option(value, label)` | item inside `select_static` / select options |
| `Select(name, $value, options)` | standalone `select_static` with callback behavior |
| `TextInput` / `TextArea` | `input` (`input_type: "multiline_text"` for TextArea), bound to a `$variable` |
| `NumberInput` | `input` with numeric behavior (`kind: "number"`) |
| `DatePicker` | `date_picker` |
| `Form(title, submit, fields, action?)` | inline `form` container: field elements + submit `button` (`form_action_type: "submit"`, name = form id) |

Notes:

- Positional arg order and zod-like prop contracts in the TS reference define
  the prompt; replicate component names/props/descriptions in the Rust library.
- `Form` must be a top-level card element; do not nest forms, tables, or charts
  inside a form.
- Names must be globally unique across the whole card. Form container name is
  `f_<form_id>`; submit button `name` is `<form_id>`; field `name` is the bound
  `$variable` without the leading `$`.
- `element_id` is capped at 20 chars by Feishu; keep ids stable so the host can
  patch components where supported.
- `Form` title is stored in the `FormSpec` for the host/UI; the inline card form
  has the field elements and submit button.

## Interaction model

> Refined and superseded where conflicting by [`docs/adr/0008-feishu-channel-runtime-callbacks-host-boundary.md`](adr/0008-feishu-channel-runtime-callbacks-host-boundary.md).

`card.action.trigger` callback → normalized `Interaction`:

```rust
// conceptual shape
struct Interaction {
    action_id: Option<String>,
    value: Option<Value>,
    patch: Option<Object>, // form submit field-name batch
}
```

Decode rules (refined in ADR 0008; strict `CallbackError` on malformed input):

- **Envelope**: accept the whole callback, `{event:{action}}`, or
  `{action}`; prefer `event.action`; tolerate extra fields.
- **Button click** → `{ action_id }` from `action.value` string or
  `{actionId}`.
- **Standalone Select** → `{ action_id, value }` from `action.option` (value
  is the option string).
- **Standalone input** → `{ action_id, value }` from `action.input_value`;
  when `action.value.kind == "number"`, coerce with the reference number
  syntax, keeping the raw string if unparseable.
- **Form submit** → `{ action_id: form_id, patch }` only when `action.form_value`
  is an object:
  - `form_value` keys are field names (no `$`); patch keys stay field names
    (matching core `SubmitForm`), not `$variables`.
  - Feishu may omit the submit button's `value`; fall back to the submit
    button's `name` (= form id). Missing form id is a `CallbackError`.
  - Match the form id to its `FormSpec`: filter patch keys to declared fields,
    coerce numeric fields, drop invalid numeric values (keep current); when no
    `FormSpec` matches, pass field-name keys through without coercion.
  - Absent `form_value` does not fabricate a patch.

Interaction application (deterministic, no model call; host keeps the live
`FeishuSession` in memory and persists `MessageRecord { source, state }`):

1. `apply_interaction` routes: `patch` present → `SubmitForm` (action id must
   resolve to a served form instance path); else `value` present →
   `FieldChange`; else `TriggerAction`.
2. Core applies the command: `FieldChange` updates the bound field;
   `SubmitForm` stores field-name values, validates, then runs the form's
   on-submit action plan; `TriggerAction` runs its action plan.
3. Re-evaluate and compile the card; return `RenderResult` with the updated
   record, effects/events, diagnostics, and forms.
4. Host updates the same message in place; saves the new `MessageRecord`.

`apply_interaction` is the single primitive; `apply_action` and `submit_form`
are sugar. Malformed host interactions (both `value` and `patch`, missing or
unparseable id/path, missing field value) return the unchanged card with a
one-shot `runtime-error` diagnostic. Preview renders are quiet (no tool calls;
effects/events empty; interactions rejected) and debounced by the host.

## Streaming / updates

- **Preview**: `FeishuSession` Streaming mode renders the accumulating
  snapshot (pending tail implicitly closed, pending diagnostics suppressed) on
  each `push_source`; host edits the message with the partial card (debounced,
  e.g. ~500ms-1s) and may skip unchanged cards. No last-newline cut and no
  timer/async helper in the crate.
- **Final**: `finish_source` promotes to Ready, runs live Queries, and returns
  the final card; host replaces/patches the same card and persists
  `MessageRecord {source, state}`.
- Update mechanisms owned by host (three tiers):
  1. full message update (`PATCH /open-apis/im/v1/messages/:message_id`) or
     CardKit entity replacement;
  2. CardKit component-level add/update/delete/props updates (stable
     `element_id` enables this);
  3. streaming text updates (typewriter).
- Native CardKit `streaming_mode` conflicts with card callback updates: card in
  streaming mode cannot be updated directly from a card callback. The first
  version intentionally does not use CardKit streaming; partial-preview via
  message edit is the path. A future two-phase flow must disable streaming
  before delivering the final interactive card.

## Hard constraints & validator

Documented/observed limits to validate or keep in mind:

- Single card: **≤ 200 elements/components**; renderer silently truncates the
  body at 200 and validator rejects over-limit cards.
- **≤ 5 tables** and **≤ 5 charts** per card.
- Card JSON 2.0 requires Feishu client **≥ 7.20**.
- Card size limit: compact serialized UTF-8 JSON **≤ 30,000 bytes**.
- Callback must be acknowledged within **3 seconds**; host must ack then patch.
- Globally unique non-empty `name` values across the card; validator rejects
  duplicates.
- No iframe / arbitrary HTML/JS inside cards; tag whitelist rejects unknown
  tags. Native images require uploaded `img_key`; arbitrary URLs are markdown
  links.
- Cards can be updated for 14 days (CardKit entity); streaming operations rate
  limits per Feishu docs (e.g. 10 ops/sec/card).

Validator (`validate_feishu`) checks the ADR 0008 structural contract:
schema/envelope shapes (`streaming_mode: true` rejected), tag whitelist, unique
names, form top-level/nesting/submit rules, element/table/chart counts, table
`page_size` and column/row consistency, chart spec type, non-empty unique
`element_id` ≤20 chars, and the 30,000-byte compact size limit. Renderer caps
are silent and deterministic; empty body/error/notification defaults use
neutral `…` rather than hardcoded English error copy, while the reference's
non-error optional-label fallbacks (`Submit`, `Select`, `Pick a date`, `Value`,
`Enter a value`, `image`, `Column N`) remain when the model omits a label.
Generated-name collisions return the neutral `…` fallback card plus a
non-fatal `render-error` diagnostic instead of emitting duplicate names.
Fallback notification text is exposed through `FeishuCard::fallback_text()`.

## Testing requirements

- Unit tests for rendering, callback decode (button/select/input/form),
  no-`value` form fallback, numeric coercion, interaction re-render, limits.
- Golden/schema tests for the full component vocabulary; every golden card is
  validated by the structural validator.
- Port/translate reference scenarios from `packages/channels/src/__tests__/`
  (feishu tests, samples, fixtures) into Rust tests.
- A real OpenUI Lang sample program must compile to a valid Feishu card that
  renders readably; keep an English sample as fixture (card copy is
  model-generated; don't hardcode locale text in library code).

## Reference files (TS prototype)

On the `SXongin/openui` fork, branch `feat/channels-feishu` (commit
`7c49a04d5`, Refs #1951):

- `packages/channels/src/feishu/{index,types,library,payload,stream}.ts`
- `packages/channels/src/core/{engine,walker,types,store,index}.ts`
- `packages/channels/src/__tests__/feishu.test.ts` + fixtures/validators

Use as behavioral reference; do not copy without preserving MIT attribution.
