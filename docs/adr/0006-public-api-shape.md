# Public API shape: module-first core, session runtime, channel-owned surface

> **Amendment (2026-12-27) — Spec 2 interim public surface:** Spec 2 (#22)
> landed these public additions ahead of the runtime:
> `parse_with_functions`/`parse_with_functions_and_limits`;
> `parser::{CustomFunction, CustomFunctions, CustomFunctionError}`;
> `StreamParser`/`StreamSnapshot`; `merge_statements`/`MergeResult`;
> `serialize::serialize`/`serialize_tree` over `ProgramSnapshot`/
> `EvaluatedTree` and `ValidatedLibrary`; and the `validation` module
> (`validate_value`, `ValidationRule`, `ValidationResult`). `ProgramSnapshot`
> also exposes the Spec 2 analysis/evaluation accessors (`entry`, `unresolved`,
> `orphans`, `is_incomplete`, `evaluated_tree`, `state_defaults`). The future
> `RuntimeSnapshot`-facing `serialize(&RuntimeSnapshot, &ValidatedLibrary)`
> convenience will delegate to the Spec 2 serializer rather than replacing it.

> **Amendment (2026-12-27) — `StreamParser` custom functions:** `StreamParser`
> also accepts `with_functions(library, functions)` and
> `with_limits_and_functions(library, limits, functions)`. The stored registry
> is used for staged snapshots and `finish`, so streaming evaluation matches
> `parse_with_functions` / `parse_with_functions_and_limits`; `new` and
> `with_limits` keep the empty registry behavior.

> **Amendment (2026-12-27) — host-initiated Query refresh command:**
> `Command` gains `Refresh { query: String }` to complete the host side of
> `HostEffect::Refresh(RefreshSchedule)`. In `Ready` mode the runtime forces
> the named Query statement to fetch again (issuing a fresh `ToolCall` and,
> when configured, a fresh `RefreshSchedule` with the new request generation
> and interval seconds); an unknown query name is a diagnostic no-op. Non-
> positive or invalid refresh intervals emit no schedule, and core continues
> to own no timer.

> **Amendment (2026-12-28) — Spec 4 form descriptor metadata:** Spec 4 (#24,
> #61) adds the additive profile and descriptor surfaces channels need without
> changing runtime semantics. `FieldComponentProfile` gains
> `from_binding`/`with_name_from_binding` and `name_from_binding` so a field
> profile can derive its field name from its bound `$variable` with the
> leading `$` stripped. `FormComponentProfile` gains optional `title_prop` and
> `submit_prop` builders. `FormFieldSpec` exposes optional `label()` and
> `options()` metadata captured from the profile-declared label/options props
> (component instances inside options metadata, such as option components, are
> exposed as ordered objects of their plain prop values), and `FormSpec`
> exposes optional `title()` and `submit()` metadata. Runtime construction
> still validates every referenced component prop (skipping the name prop only
> for binding-derived field profiles); `RuntimeProfile::reference()` and all
> existing storage, validation, event, and action behavior remain unchanged.

CrabUI's `crabui` crate is a module-first public API (`library`, `parser`,
`message`, `prompt`, `value`, `runtime`, `effects`, `serialize`, `diagnostics`,
`limits`) with curated root re-exports of the primary host vocabulary and entry
points (no `prelude`, no single god-facade). Lexer/statement-boundary scanner,
syntax AST, analyze/link pass, evaluator internals, action-plan compilation,
and state/form storage internals stay private. `Value` is a `#[non_exhaustive]`
plain-data enum (`Null`, `Bool`, `Number(Number)`, `String`, `Array`, `Object`)
where `Number` is a public finite-only newtype and `Object` is a public ordered
map wrapper that hides `indexmap`; serialization and checked `serde_json`
conversions live on these types. Evaluator-internal component/action/binding
nodes use a private evaluation representation and never appear in public
`Value`, state, event, or tool payloads; component/action/form identity is
exposed through the public evaluated-tree metadata instead.

`LibrarySpec` is a public lossless serde data model (`from_json_str` /
`from_json_value`, `validate() -> Result<ValidatedLibrary, SpecErrors>`).
`ValidatedLibrary` is opaque and cheap to `Clone` (internally `Arc`-backed);
stateless readers borrow it, while `Runtime`, `StreamParser`, and
`FeishuChannel` store clones. Parsing is exposed as
`parse(source, &ValidatedLibrary) -> ProgramSnapshot` and
`parse_with(source, &ValidatedLibrary, &Limits) -> ProgramSnapshot`.
`StreamParser::new(library)` / `with_limits(library, limits)` accepts
delta-append `push(&mut self, chunk: &str) -> StreamSnapshot` and consuming
`finish(self) -> ProgramSnapshot`, and exposes the accumulated source.
`ProgramSnapshot` has private fields with `statements()`, `diagnostics()`, and
`is_empty()` accessors; `StreamSnapshot` exposes `program() ->
&ProgramSnapshot`, `is_incomplete()`, and `has_implicit_close()`. Statement
metadata is lightweight (`StatementSummary { name, kind, span }`,
`StatementKind::{Query, Mutation, State, Value}`, UTF-8 byte `Span`). Incremental
editing is public as `merge_statements(current, patch, &ValidatedLibrary) ->
MergeResult` (merged source plus diagnostics, `#[non_exhaustive]` so metadata
can be added). `Message` is a public data struct `{ content, context,
attributes, ended }` with tolerant `parse_message`/`build_message` (no
`Result`): content/context last-wins, ordered attribute pairs, end-marker
presence. Prompt generation is
`generate_system_prompt(&ValidatedLibrary, &PromptOptions) -> String` with a
`#[non_exhaustive]`, `Default` options type. Canonical serialization is
`serialize(&RuntimeSnapshot, &ValidatedLibrary) -> String`.

The runtime is an immutable `Runtime` configured with
`Runtime::new(library: ValidatedLibrary, config: RuntimeConfig) ->
Result<Runtime, ConfigError>` plus per-message `Session`s.
`RuntimeConfig` is `#[non_exhaustive]` with public fields `profile`,
`tools: ToolCatalog`, `custom_functions: CustomFunctions`, and `limits:
Limits`, and `Default` uses an empty/neutral profile (no form roles), empty
catalog/functions, and default limits. Conformance explicitly selects
`RuntimeProfile::reference()`; channels construct and supply their own
profiles via public `RuntimeProfile` construction methods. `ToolCatalog` is an
ordered, case-sensitive list of tool names (the host executes tools). Custom
functions are `Arc<dyn CustomFunction + Send + Sync>` values with
`CustomFunction::call(&self, args: &[Value]) -> Result<Value,
CustomFunctionError>`, a registry supporting `insert`/`FromIterator`, and
closure support. `Runtime` is `Send + Sync`; `Session` is `Send`.

`Runtime::streaming(&self) -> (Session, RuntimeOutcome)` and
`Runtime::ready(&self, source: &str, persisted: PersistedMessageState) ->
(Session, RuntimeOutcome)` open sessions. `Session` methods: `push_source(&mut
self, chunk: &str) -> RuntimeOutcome`, `finish_source(&mut self) ->
RuntimeOutcome` (promote to Ready and start queries), `replace_source(&mut
self, source: &str) -> RuntimeOutcome` (full source replacement),
`apply_edit(&mut self, patch: &str) -> RuntimeOutcome` (runs incremental
`merge_statements` and re-evaluates), and `dispatch(&mut self, command:
Command) -> RuntimeOutcome`; accessors are `snapshot() -> &RuntimeSnapshot` and
`persisted_state() -> PersistedMessageState`. Invalid mode transitions
(`push_source` in Ready, `finish_source` twice, `replace_source`/`apply_edit`
in Streaming, `dispatch` in Streaming) are diagnostic no-ops, never panics.
`RuntimeOutcome` is `#[non_exhaustive]` with public fields `effects:
Vec<HostEffect>`, `events: Vec<HostEvent>`, `diagnostics: Vec<Diagnostic>` (only
diagnostics produced/changed in this revision), `mode: RuntimeMode`, and
`revision: u64`. `RuntimeMode::{Streaming, Ready}`. `RuntimeSnapshot` keeps
fields private and exposes typed borrowed views via accessors for the evaluated
tree, public state, form fields/values, validation, query/mutation statuses,
diagnostics (the full current set), mode, and revision. The evaluated tree is
a public read-only vocabulary (`EvaluatedTree` / `Node` / `ComponentInstance`
and related metadata types) exposing deterministic instance paths, component
names, ordered evaluated props/values, children, and form/field/action identity
metadata that channel walkers need; all view/status/validation types are
public read-only types (`QueryStatus`, `MutationStatus`, etc.).
`PersistedMessageState` is opaque `Clone + Debug + Default + Serialize +
Deserialize`. Host persistence stores source plus this persisted state; live
ephemeral state (query results, pending tool requests, suspended mutation
plans) stays in the live `Session`, and reopening from a fresh session re-issues
queries.

`Command` variants are `FieldChange { target: InstancePath, value: Value }`,
`TriggerAction { component: InstancePath }`, `SubmitForm { form: InstancePath,
patch: Object }`, and `ResolveTool { request_id: RequestId, outcome:
ToolOutcome }`. `InstancePath` is a public opaque value with a stable
`Display`/`FromStr`/`as_str` string encoding (channels use that string as
callback action IDs and parse callbacks back). `RequestId` is an opaque
serializable/hashable ID. `HostEffect` is `ToolCall(ToolRequest)` or
`Refresh(RefreshSchedule)`; `ToolRequest { request_id, tool, arguments:
Object, kind: ToolKind }` with `ToolKind::{Query, Mutation}`; refresh
descriptors are opaque/`#[non_exhaustive]`. `ToolOutcome::{Success(Value),
Error(ToolError)}` with `ToolError { code: Option<String>, message: String }`.
`HostEvent` carries a typed `HostEventKind::{ContinueConversation { message,
context }, OpenUrl { url }, CustomAction { name, params: Object }}` plus the
§6.3 form snapshot fields (`form_name`, typed `form_state`). Effects/events are
handed to the host once per revision and resolved through `Command::ResolveTool`.

Core `runtime` exports public `FormSpec` / `FormFieldSpec` descriptor structs
(`#[non_exhaustive]` with accessors for form instance path and ordered fields:
name, target variable, binding, kind/componentType, descriptor action
metadata); channels build them from the runtime profile and read them when
decoding form callbacks, while hosts only pass them back from render results.
Exact `Diagnostic` fields/codes and numeric limit defaults remain owned by the
error/limits decision; `Limits` is a `#[non_exhaustive]` `Default` type with
builder methods in `limits`. Public error placement: `SpecError`/`SpecErrors`
in `crabui::library`; `ConfigError` in `crabui::runtime`; `Diagnostic` in
`crabui::diagnostics`; `CallbackError`, `ValidationIssue`/`ValidationErrors` in
`crabui-channel-feishu`. There is no cross-crate umbrella error enum in
v0.1.0 and public types do not require `thiserror` (manual `Display`/`Error`
implementations are fine). `Result` is used for construction/config validation
and callback decoding; per-message parse/eval/dispatch failures are diagnostics
in outcomes.

`crabui-channel-feishu` owns its channel vocabulary (refined by ADR 0008):
`feishu_library() -> LibrarySpec`, `feishu_system_prompt(&PromptOptions) ->
String`, `FeishuConfig` (`#[non_exhaustive]` public `tools`,
`custom_functions`, `limits`; `Default` empty), `FeishuChannel::new(
FeishuConfig) -> Result<FeishuChannel, ConfigError>` (owns a core `Runtime` with
the fixed Feishu library/profile; `Send + Sync`), and a session-centric API:
`open_streaming() -> (FeishuSession, RenderResult)` and
`open_ready(&MessageRecord) -> (FeishuSession, RenderResult)` (host creates a
fresh record with `MessageRecord::new(source)`; reopening a stored record
re-runs queries). `FeishuSession` exposes `push_source`, `finish_source`,
`replace_source`, `apply_interaction(Interaction)`, sugar
`apply_action(action_id: &str)` / `submit_form(form_id: &str, patch: Object)`,
`dispatch_command(Command)`, and accessors `snapshot() -> &RuntimeSnapshot` and
`record() -> MessageRecord`. The host keeps live `FeishuSession`s in memory per
message and persists only `MessageRecord { source, state }` (public fields, owned
by the Feishu crate); the channel contains no per-message session cache and no
`MessageStore` trait or storage implementation. `RenderResult` is
`#[non_exhaustive]` with public fields `card: FeishuCard`, `record:
MessageRecord`, `effects: Vec<HostEffect>`, `events: Vec<HostEvent>`,
`diagnostics: Vec<Diagnostic>` (full current snapshot diagnostics, plus a
one-shot channel diagnostic such as malformed-interaction `runtime-error` per
ADR 0008, not stored in the snapshot/record), and `forms:
Vec<FormSpec>`; internal action map/chart data stays private. `FeishuCard` is
an opaque serializable wrapper with JSON export/conversion (`Serialize`,
`as_json`/`into_json`) and `fallback_text() -> &str`. `Interaction` is the single normalized public struct
`{ action_id: Option<String>, value: Option<Value>, patch: Option<Object> }`;
`decode_card_action(payload: &serde_json::Value, forms: &[FormSpec]) ->
Result<Interaction, CallbackError>` normalizes button/select/input/form
callbacks and rejects malformed payloads; `validate_feishu(&FeishuCard) ->
Result<(), ValidationErrors>` is separate. `apply_interaction` translates an
`Interaction` into typed core commands using the session/record context.
`crabui-channel-feishu` re-exports every core type that appears in its public
signatures (`Value`, `Object`, `PersistedMessageState`, `HostEffect`,
`HostEvent`, `Command`, `InstancePath`, `RequestId`, `ToolCatalog`,
`ToolOutcome`, `ToolError`, `CustomFunctions`, `Limits`, `RuntimeProfile`,
`FormSpec`, `Diagnostic`, `RuntimeSnapshot`, etc.) at its crate root so a
channel-only host does not need a separate `crabui` dependency for typing.
Output-only public structs are `#[non_exhaustive]` where practical so fields can
be added without breaking callers; input data hosts construct directly keeps
public fields/constructors.

## Considered Options

- Single flat facade or fully modules-only: rejected; module-first with curated
  root re-exports keeps boundaries visible while making the main host workflow
  ergonomic.
- Pure functions with opaque state tokens or parse/eval primitives only:
  rejected because ephemeral runtime state (pending tool requests, suspended
  mutations, streaming mode) needs a clear owner; the per-message `Session`
  matches the host's live-message lifecycle while persistence stays explicit.
- Core-owned generic `RenderResult`/`Interaction`/`MessageStore`: rejected;
  channel concepts start in `crabui-channel-feishu`, and core exposes neutral
  `RuntimeSnapshot`/`Command`/`HostEffect`/`HostEvent` instead.
- Host-implemented `MessageStore` trait or in-crate store/session cache:
  rejected because the crate should own no storage or per-message state; hosts
  persist `MessageRecord` and hold live sessions themselves.
- `serde_json::Value` in runtime-facing APIs: rejected to keep finite-number
  and ordered-object semantics explicit; raw JSON is limited to library schema,
  card JSON, and callback input.
- Public syntax AST/evaluator internals: rejected; a public read-only evaluated
  tree gives channel walkers what they need without freezing parser internals.
- `Value::Number(f64)`: rejected because a public variant cannot enforce the
  finite-only invariant; wrapped in a public `Number` newtype instead.
- `MessageRecord` in core or default reference runtime profile: rejected to
  keep channel persistence vocabulary out of core and avoid making conformance
  component names default runtime behavior.
- Record-in/record-out stateless Feishu functions: rejected because they lose
  ephemeral query/mutation state between callbacks; the channel mirrors the
  core's per-message session instead.
