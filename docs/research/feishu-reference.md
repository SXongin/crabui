# Research: Feishu TS reference implementation behavior and tests

Date: 2026-12-24
Ticket: Research: Feishu TS reference implementation behavior and tests
Primary source: `SXongin/openui` branch `feat/channels-feishu`, commit `7c49a04d52c2071ec46a1b02f27db9ce21cf8f94` (dated 2026-12-14, MIT).

Files inspected: `packages/channels/src/feishu/{library,payload,stream,types,index}.ts`, `packages/channels/src/core/{engine,walker,store,types,index}.ts`, `packages/channels/src/ui/types.ts`, `packages/channels/src/__tests__/{feishu,interaction,engine,golden,schema}.test.ts`.

## Component library / mapping (`feishu/library.ts`)

- Renders **one** Card JSON 2.0 document `{schema:"2.0", config, header, body:{elements}}`; header is card-level and uses a sentinel `HEADER_MARKER = "__openuiFeishuHeader"` finalized into `header.title` (`plain_text`, template `blue`). Fallback text from first text element, truncated to 200 chars; default `"OpenUI message"`.
- Components defined with `defineBlockComponent` (`def`/`dataDef`):
  - `Header`, `Section`, `Markdown`, `Context`, `Divider`, `Field`/`Fields`, `Quote`, `Code`, `List`, `Table`, `Image`, `Chart`, `Button`, `LinkButton`, `Actions`, `Option`, `TextInput`, `TextArea`, `NumberInput`, `Select`, `DatePicker`, `Form`, `Root`.
- Specifics observed:
  - `Fields` truncates to at most 5 items with a `console.warn`.
  - `Table` is native `table`; page size capped at `min(max(rows,1),10)`; prompt says at most 5 tables per card.
  - `Chart` emits native `chart` with VChart spec (`bar`/`line`/`pie`/`area`); prompt says at most 5 charts per card.
  - `Button` uses callback behavior `{actionId}`; `LinkButton` uses `open_url`; styles map to primary/danger/default.
  - Inputs/selects use `fieldName(target) = target.replace(/^\$/, "")`; `$` is stripped from Feishu `name`, and names are **not** truncated (only `element_id` is capped at 20 chars).
  - `Form` is top-level, has inline `form` container + submit button (`form_action_type: "submit"`, name = form id); field elements + title stored in `FormSpec`.
  - `MAX_ELEMENTS = 200`; body elements truncated with warning.
  - System prompt (`buildSystemPrompt`) includes tool specs and rules (prefer native Table/Chart, at most 5 each, keep within 200 elements).

## Callback normalization (`feishu/payload.ts`)

- `decodeCardAction(payload, form?)` accepts whole envelope or `event`, reads `payload.event.action ?? payload.action`.
- Shapes:
  1. **Button**: `action.value` string or `{actionId}` → `{ actionId }`.
  2. **Standalone input**: `action.input_value` → `{ actionId, value }`; if `action.value.kind === "number"` coerces numeric strings (supports comma thousands) with `parseNumber`, falling back to raw string if unparseable.
  3. **Standalone select**: `action.option` → `{ actionId, value }`.
  4. **Form submit**: `action.form_value` object → patch with keys restored to `$name`; numeric coercion against `form.fields[].kind`; invalid numeric strings are **dropped** (keep current value). Form id = `actionId ?? action.name`; returns `{actionId: formId, formId, patch}` or `{patch}` if no id.
- `parseNumber` regex accepts optional commas, decimals, signs; does not accept blank.

## Interaction engine / store (`core/engine.ts`, `core/store.ts`, tests)

- `createEngine({channel, library, store?, tools?, quiet?})` returns Engine with methods (from tests): render, applyInteraction, applyAction, submitForm; `applyAction` and `submitForm` are sugar over `applyInteraction`.
- Behaviors captured by tests:
  - Counter render → `+1` → reset round-trips state and re-renders.
  - Patch-only interaction re-renders with merged state; unknown actionId is a no-op re-render.
  - Batched submit merges patch before running plan.
  - Bound input sets its target variable from interaction value.
  - Unparseable source falls back to channel error message.
  - Option-based control with no options is skipped.
  - Fallback text comes from first header/section.
- Store interface is minimal (`core/store.ts`, 20 lines) — host supplies persistence; likely `{source, state}` keyed per message.

## Streaming preview (`feishu/stream.ts`)

- `createCardPreview(edit, render, {interval = 500})`: accumulates deltas, debounces edits, renders only the **complete-line prefix** (`buf.lastIndexOf("\n")`), skips empty body or channel error text, dedupes identical JSON, swallows preview errors; `dispose()` cancels timer and awaits in-flight chain.
- Intended for `quiet: true` engine with no tool provider; final render replaces preview. Comments explicitly say native CardKit `streaming_mode`/typewriter is a separate host-owned path.

## Tests / fixtures (`__tests__/`)

- `feishu.test.ts` (220 lines) cases:
  - renders one Card JSON 2.0 document with native header
  - button callback decodes action id and updates card
  - standalone select callback carries option
  - form submit works when Feishu omits button `value`
  - form submit restores `$` names, coerces numbers, runs form action
  - long form/field names survive no-value fallback
  - standalone `NumberInput` coerces callback value
  - captured live callbacks decode to engine interactions
  - validator catches duplicate names and nested forms
  - streamed previews are debounced and skip incomplete programs
- `golden.test.ts` + `schema.test.ts` validate golden scenarios against platform schemas; `__tests__/fixtures` and `__tests__/schemas` directories exist.
- Other channel tests (`discord`, `slack`, `teams`, `telegram`, `whatsapp`) share `core/engine.ts` and `core/walker.ts`.

## Discrepancies / gaps vs `docs/feishu.md`

1. `docs/feishu.md` lists `Select(name, $value, options)` and DatePicker etc.; reference implementation is the source of truth for exact prop schemas/descriptions — port/translate from `library.ts` descriptions (e.g. Fields max 5, Table max 5, Chart max 5, 200 elements).
2. `docs/feishu.md` says "numeric coercion using stored FormSpec"; reference drops unparseable numeric values (keeps current) rather than leaving string; reference also returns `formId` alongside `actionId` in decoded form interactions, whereas conceptual `Interaction` has only `action_id/value/patch`.
3. Reference `decodeCardAction` accepts `action.name` fallback for form id (matches docs). Long names are **not** truncated; docs note element_id cap 20 chars.
4. Reference `stream.ts` is a debounced complete-line preview helper in the Feishu package; no CardKit typewriter implementation.
5. Reference has no explicit validator implementation in `feishu/` dir beyond tests catching duplicate names/nested forms; `docs/feishu.md` expects a broader `validate_feishu` validator (tags, counts, limits) — Rust implementation will need to define more rules than the TS prototype.
6. Reference `FeishuCardAction` types include optional `schema`, `header`, `event.token/operator`, `timezone`; callback parser tolerates envelope or event body.

## License / attribution

- `SXongin/openui` branch is MIT (derived from Thesys OpenUI). Any code/descriptions/test scenarios ported must preserve MIT copyright in `NOTICE`; descriptions in `library.ts` are model-facing prompt text and can be re-expressed in Rust with attribution.
