# Evaluator, state, forms, actions, and host effects model

> **Amendment (2026-12-27) — Spec 2 pure evaluation landed:** Spec 2 (#22)
> landed the pure pieces this ADR assumes: finite `Value`/`Number`/`Object`,
> the pure evaluator and built-ins (`@Sort` backed by pinned
> `icu_collator =2.1.2`), the synchronous custom-function registry, pure
> action-expression summaries and state defaults, and the canonical
> `validation` rule engine (`regex =1.13.2`). Those pieces are the inputs to
> the Spec 3 runtime; stateful runtime, sessions, forms, action execution,
> and host effects remain Spec 3 work.

> **Amendment (2026-12-27) — Spec 3 stateful runtime and reference profile
> landed:** Spec 3 (#23, tickets #52–#58) landed the immutable `Runtime`,
> per-message `Session` with `Streaming`/`Ready` modes, profile-driven form
> and field semantics with canonical validation gating, action-plan execution
> and typed host events, `Query`/`Mutation` lifecycles with `Command::Refresh`
> and host-owned `RefreshSchedule` effects, `PersistedMessageState`, the
> public `runtime`/`effects` surface, and `RuntimeProfile::reference()` for
> the vendored fixture library. The public-API conformance harness now
> replays every vendored `interactions.json` fixture through the reference
> profile and scripted host loop with the strict xfail manifest empty; named
> tests in `crates/crabui/tests/runtime_deviations.rs` pin the issue #17
> checklist. Streaming previews recompute pristine defaults from the current
> source so partial pending identifiers cannot leak state keys into Ready.

CrabUI's OpenUI 1.0 runtime is a synchronous deterministic state machine over
immutable snapshots; the host owns async tool execution, timers, persistence,
transport, and conversation formatting. Each revision re-evaluates the whole
program with per-render memoization (no persistent dependency graph); Query
dependencies are the literal `$variables` written in its args. Runtime values
are a dedicated finite-`f64` `Value` type with insertion-ordered objects,
internal component/action/binding nodes, in-house ECMA-262 coercion, loose
equality, and `Number::toString`; non-finite results collapse to null. `@Sort`
uses a pinned Unicode collation dependency (verified by a fixture spike against
the `a, b, B, é, Z` case) rather than the OS locale. Custom functions are a
sync host registry receiving/returning `Value` with declared-return schema
checking and `runtime-error` recovery. Validation uses hand-written rules in
the spec's canonical order plus a safe regex engine with an ECMAScript
compatibility layer; problems produce structured rule/diagnostic codes, never
locale strings, and malformed patterns fail the field safely.

State is a flat `$state` store. Declaration defaults evaluate in source order
against the current store; only absent or pristine keys take new defaults,
persisted host state loads as non-pristine, explicit writes (`FieldChange`,
`@Set`, `@Reset`, form submit, host patch) clear pristine, and keys are never
deleted. Persisted message state is `$state` values + pristine markers +
form-field values; query/mutation results, statuses, refresh schedules, and
validation output are ephemeral and re-derived on load. A channel-supplied
runtime profile identifies form/field components and their props/componentType
(no reference names in core; a reference profile serves conformance fixtures).
Evaluated instances have deterministic paths (statement id or statement +
child/@Each index path); form storage is keyed by (form instance path, field
`name` prop), with nearest-enclosing-form scope. All form-scoped actions are
validated before running: submitted values/patch are stored first, but an
invalid form runs zero steps and emits no events/effects, exposing structured
field diagnostics. Events snapshot `formName`/`formState` at the moment each
step runs per language.md §6.3 (nearest form fields or page `$state` + page
fields, typed componentType, no query/mutation internals); `@ToAssistant`,
`@OpenUrl`, and custom actions become typed host events while the host formats
model text and markers. `SubmitForm` accepts a field-name patch and runs the
form component's descriptor action prop; channels decode platform callbacks
and may instead emit `TriggerAction` for a child submit button.

Action plans compile at render time: fixed arguments (`@ToAssistant`,
`@OpenUrl`, custom action params) are evaluated then, `@Set` keeps an AST
evaluated when the step runs against current state, `@Run` resolves its
query/mutation target, and `@Each` captures its element values; nested
`Action([...])` flattens, lone actions normalize, invalid steps no-op, and
plain action lists remain data. The host supplies a case-sensitive tool-name
catalog; missing names fail immediately with `tool-not-found` and hints listing
catalog names. Known Query/Mutation calls emit typed tool requests with request
IDs and host results are success `Value` or structured error outcomes. Query
lifecycle is per-statement: first fetch on entering Ready (never in
Streaming/Preview), refetch on literal dependency changes or `@Run(query)`,
defaults before first success, previous result while refetching, stale results
discarded by request generation, no cross-argument cache; refresh intervals are
host-owned with runtime-emitted schedule descriptors. On source merge, an
unchanged query keeps its result and does not refetch (implementation-defined
1.0 corner); removed statements dispose ephemeral state. Mutations are
`idle/loading/success/error`; `@Run(mutation)` suspends the action plan until
the host resolves the tool request, failure stops the remaining plan, second
runs while loading are rejected, and user interactions are rejected while a
plan is suspended. Streaming/Preview evaluates parser snapshots with no tool
calls and rejects interactions; Ready starts queries and preserves state/forms
across source replacements while pruning only ephemeral query/mutation state.
Core interactions are typed commands (`FieldChange`, `TriggerAction`,
`SubmitForm`, `ResolveTool`); unknown targets are diagnostic no-ops and each
state change re-renders deterministically.

## Intentional deviations

Choices that differ from ECMAScript, the OpenUI 1.0 spec's open corners, the
TS reference implementation, or `docs/feishu.md` are intentional and tracked
as an implementation/review checklist in
[issue #17](https://github.com/SXongin/crabui/issues/17). They include:
finite-only values with non-finite results collapsed to null; pinned Unicode
collation for `@Sort`; no cross-argument Query cache and no refetch of an
unchanged Query after merge; synchronous tool catalog and host-owned refresh
timers; rejection of interactions while a mutation-suspended plan is busy;
validation gating for all form-scoped actions; field-name `SubmitForm` patches
with descriptor form actions; profile-driven forms and instance-path storage;
and the state-default/pristine policy.

## Considered Options

- Async tool traits/callbacks in core vs a sync state machine with explicit
  host effects/results: rejected async integration because core must stay pure,
  deterministic, and free of an async runtime/transport.
- Persistent reactive dependency graph vs full snapshot re-evaluation:
  rejected the graph for complexity, stale invalidation, and no spec benefit;
  per-render memoization is sufficient and makes streaming equality natural.
- `serde_json::Value` or an embedded JS engine vs a dedicated finite `Value`:
  rejected leaking JSON number/map limitations or adding a JS runtime; only the
  spec's ECMA behaviors need exact implementation.
- Host-injected/OS locale collation vs pinned Unicode collation: rejected
  host-dependent results; a spike must confirm the dependency matches the
  fixture and the dependency policy.
- Cross-argument query cache / refetch-on-every-merge vs per-statement
  latest/previous and no unchanged-merge refetch: rejected cache retention and
  surprise tool calls; avoids undefined cache expiry.
- Single opaque `{actionId,value,patch}` interaction primitive vs typed core
  commands: rejected overloading one id across fields/forms/buttons; channel
  decoders own platform mapping.
- Channel-assembled event `formState` / channel-enforced validation vs
  core-owned form semantics: rejected pushing language-level form/validation
  rules into each channel; profile descriptors keep component names out of core.
