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

`card.action.trigger` callback → normalized `Interaction`:

```rust
// conceptual shape
struct Interaction {
    action_id: Option<String>,
    value: Option<Value>,
    patch: Option<Map<String, Value>>, // form submit batch
}
```

Decode rules (match TS reference; test with captured callbacks):

- **Button click** → `{ actionId }` from `event.action.value.actionId`.
- **Standalone Select** → `{ actionId, value }` from `event.action.option`
  (and `value.actionId`).
- **Standalone input** → `{ actionId, value }` from `event.action.input_value`
  (coerce number when `value.kind == "number"`).
- **Form submit** → `{ actionId: form_id, patch }`:
  - `form_value` keys are field names (no `$`); decoder restores `$` and coerces
    numeric fields using the stored `FormSpec`.
  - Feishu may omit the submit button's `value`; fall back to the submit
    button's `name` (= form id).
  - If `form_value` is absent, the host may pass `form_spec` so the decoder can
    use `fields[].target` to build the patch.

Interaction application (deterministic, no model call):

1. Load `{ source, state }` for the message (host store).
2. Merge `patch` into `$state` first.
3. Resolve `action_id` to:
   - button/action plan: run `@Set`, `@Reset`, `@Run` steps (queries/mutations
     via host effects), custom actions;
   - bound input/select: set its target variable to `value` (or patch value);
   - form id: merge patch, then run the form's on-submit action plan.
4. Re-evaluate and compile the card.
5. Host updates the same message in place; save the new `{ source, state }`.

`apply_interaction` is the single primitive; `apply_action` and `submit_form`
are sugar. Preview renders must be quiet (no tool calls; incomplete lines
dropped) and debounced by the host/stream helper.

## Streaming / updates

- **Preview**: render complete-line prefixes of the accumulating OpenUI Lang
  program; host edits the message with the partial card (debounced, e.g.
  ~500ms-1s). Preview engine runs without tool calls and ignores partial syntax
  errors.
- **Final**: full render with live Query data; host replaces/patches the same
  card; persist `{source, state}`.
- Update mechanisms owned by host (three tiers):
  1. full message update (`PATCH /open-apis/im/v1/messages/:message_id`) or
     CardKit entity replacement;
  2. CardKit component-level add/update/delete/props updates (stable
     `element_id` enables this);
  3. CardKit streaming text updates (typewriter).
- Native CardKit `streaming_mode` conflicts with card callback updates: card in
  streaming mode cannot be updated directly from a card callback. The first
  version intentionally does not use CardKit streaming; partial-preview via
  message edit is the path. A future two-phase flow must disable streaming
  before delivering the final interactive card.

## Hard constraints & validator

Documented/observed limits to validate or keep in mind:

- Single card: **≤ 200 elements/components**; truncate or paginate/fold
  (`collapsible_panel`) beyond that rather than emitting invalid cards.
- **≤ 5 tables** and **≤ 5 charts** per card.
- Card JSON 2.0 requires Feishu client **≥ 7.20**.
- Card size limit per Feishu docs (~30 KB serialized); keep cards compact.
- Callback must be acknowledged within **3 seconds**; host must ack then patch.
- Globally unique `name` values across the card; reject duplicates.
- No iframe / arbitrary HTML/JS inside cards; don't design components needing
  it. Native images require uploaded `img_key`; arbitrary URLs are markdown
  links.
- Cards can be updated for 14 days (CardKit entity); streaming operations rate
  limits per Feishu docs (e.g. 10 ops/sec/card).

Validator (`validate_feishu`) should check at least: schema/envelope keys,
allowed `tag` whitelist, unique names, form nesting/submit rules, table/chart
limits, element count, element_id constraints, table/chart structural limits
per Feishu docs.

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
