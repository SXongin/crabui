# CrabUI

CrabUI is a headless, transport-agnostic Rust engine for OpenUI Lang with
native surface compilers (Feishu first).

## Language

**OpenUI 1.0 baseline**:
The pinned OpenUI contract CrabUI v0.1.0 targets: `language.md`, `prompt.md`,
and `overview.md` at upstream commit `06ecd41` (2026-10-14), together with
`spec/fixtures/1.0` (59 conformance cases).
_Avoid_: OpenUI latest, OpenUI main, OpenUI 1.1

**Vendored spec snapshot**:
A verbatim copy of one upstream OpenUI spec version and its fixtures stored
under `tests/fixtures/openui/<version>/`, with the upstream MIT license and an
`UPSTREAM.md` provenance note. Only the targeted version lives on `main`;
upgrading replaces the snapshot directory.
_Avoid_: local spec copy, upstream mirror, spec dump

**Program conformance**:
Passing all vendored OpenUI 1.0 program fixtures — parser plus evaluator
produce the expected canonical JSON under the fixture comparison rules.
_Avoid_: spec compliance, full conformance

**Interaction conformance**:
Passing the vendored OpenUI 1.0 interaction fixtures by replaying
renderer/action interactions and matching host events and final state.
_Avoid_: UI conformance, runtime conformance

**Official OpenUI upstream**:
The `thesysdev/openui` repository maintained by Thesys Inc. (MIT), the only
third-party upstream whose attribution the core requires.
_Avoid_: upstream main, OpenUI latest

**First-party reference fork**:
The `SXongin/openui` branch `feat/channels-feishu`, owned by the CrabUI
maintainer and treated as own work for sourcing and attribution even though it
inherits the OpenUI MIT notice.
_Avoid_: reference repo, TS implementation

**Ported expression**:
Code, prompt text, schemas, tests, or fixtures copied or closely translated
from a third-party upstream; it requires an origin header comment and a
`NOTICE` entry. Independently re-derived behavior is not ported expression.
_Avoid_: derived code, ported feature

**LibrarySpec**:
The JSON document describing a component library for OpenUI 1.0: optional
`id`, `version`, and `root`, the validation schema, derived component,
function, and action signatures/descriptions, and optional component groups.
_Avoid_: library definition, component catalog

**Library schema**:
The `schema` section of a LibrarySpec; the single source of truth for
component props and their order, including `$defs`, custom function/action
params, and action expression refs.
_Avoid_: spec schema, component schema

**Derived signature**:
The one-line component/function/action signature rebuilt from the library
schema, retaining `$binding<...>` markers only carried by the stored
signature. The schema wins when stored and derived signatures disagree.
_Avoid_: generated prompt line, signature string

**Validated library**:
The view derived from a LibrarySpec after validation: per-component prop
order, required/optional flags, types, action refs, and binding markers used
by parsing, evaluation, and prompt generation.
_Avoid_: compiled spec, runtime library

**Message protocol**:
The host-stored response envelope of `]]>openui:` marker lines: `content`
sections, optional `context` sections, and an `end` marker, with the last
`content` section winning.
_Avoid_: OpenUI wrapper, marker format

**Statement boundary**:
The newline position that ends an OpenUI Lang statement under the shared
streaming/editing rules, including bracket depth, multiline strings, and
multiline ternaries.
_Avoid_: line split, statement delimiter

**Pending tail**:
The source text after the last completed statement, parsed on every streaming
chunk after implicit closing.
_Avoid_: partial statement, buffer remainder

**Implicit closing**:
The streaming repair that closes an unterminated string and unclosed brackets
in the pending tail while keeping bracket mismatches from popping the stack.
_Avoid_: auto-complete, stream fixup

**Fallback entry**:
When no `root` statement exists, the first value statement whose value calls
the library's root component; it renders with a non-fatal `no-root` error.
_Avoid_: default root, root fallback

**Runtime snapshot**:
The immutable result of one evaluation revision: evaluated tree, public state
view, form fields, validation, query/mutation status, typed host effects/events,
and diagnostics.
_Avoid_: render state, eval cache

**Streaming mode** / **Ready mode**:
Runtime modes where Streaming/Preview evaluates parser snapshots without tool
calls or accepted interactions, and Ready promotes the finished program, starts
Queries, and preserves persistent state/forms across source updates.
_Avoid_: preview mode, live mode

**Pristine state**:
A `$state` key that still holds its automatically applied declaration default
and may be replaced by a later default; any explicit write clears pristine.
_Avoid_: untouched state, default flag

**Persisted message state**:
The serializable host-saved runtime state: `$state` values, pristine markers,
and form-field values; query/mutation results, statuses, schedules, and
validation are ephemeral.
_Avoid_: saved state, message snapshot

**Message record**:
The host-persisted record of one channel message: its source text plus its
**Persisted message state**. The host owns storage and keeps live message
sessions in memory; the channel crate provides no store implementation.
_Avoid_: message store, session cache

**Feishu card interaction**:
A normalized `card.action.trigger` callback from Feishu: a button/action
reference, a control change with a value, or a form submit with a field-name
patch, decoded into `Interaction` for deterministic re-render.
_Avoid_: callback payload, event body

**Preview card**:
A Streaming-mode card rendered from a Feishu session while source is still
arriving, without tool calls, effects, or accepted interactions; the host
debounces and replaces it with the final Ready-mode card.
_Avoid_: streaming card, partial render

**Runtime profile**:
Channel-supplied descriptors mapping library components to form/field roles
and props/componentType, with a reference profile for conformance fixtures.
_Avoid_: form config, component metadata

**Instance path**:
A deterministic identifier for an evaluated component or form instance
(statement id or statement plus child/`@Each` index path), with prop name
segments escaped so arbitrary library prop names stay distinct, used for
interaction targets and form scoping.
_Avoid_: element id, node path

**Host tool catalog**:
The synchronous case-sensitive list of tool names the host supplies to the
runtime for Query/Mutation resolution and `tool-not-found` hints.
_Avoid_: tool registry, executor

**Host effect** / **Host event**:
Typed runtime output where effects request tool calls or refresh scheduling and
events report structured actions (`continue_conversation`, `open_url`, custom
action) for the host to deliver.
_Avoid_: callback, side effect

**Diagnostic**:
A structured failure report in the OpenUI error-object shape — source stage,
stable string code, statement/component/path locations, message, hint, optional
tool name, and warning severity only when non-fatal — that reports a failure
without capturing control flow. Codes are stable; prose is informational.
_Avoid_: error event, log line

**Safety limit**:
A host-configurable bound on untrusted program input or work — source size,
statement count, nesting depth, evaluation steps, or regex pattern size — that
prevents unbounded parsing or evaluation. Exceeding one reports
`limit-exceeded` (or fails the affected field for patterns).
_Avoid_: quota, timeout

**Conformance fixture**:
One vendored OpenUI 1.0 case directory under
`tests/fixtures/openui/1.0/` holding input (`input.oui` or `chunks.json`) and
`expected.json`, with optional interaction, edit, or validation files.
_Avoid_: test file, upstream example

**Xfail manifest**:
The root-level `tests/conformance/openui-1.0-xfail.json` mapping known-failing
**Conformance fixtures** to a reason and target milestone; strict, so an
unexpected pass or stale id fails the suite.
_Avoid_: skip list, ignore file

**Reference fixture runner**:
The deterministic conformance harness adapter that maps OpenUI interaction
fixtures to core runtime commands and compares host events and final state
using the reference runtime profile, without rendering cards.
_Avoid_: mock renderer, UI test driver

**Local prompt golden**:
A checked-in expected system prompt for a specific library that is a CrabUI
regression snapshot, not part of upstream OpenUI conformance.
_Avoid_: upstream prompt fixture, prompt baseline
