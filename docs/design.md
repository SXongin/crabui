# CrabUI — Design & Implementation Plan

> Status: implemented baseline for v0.1.0; P0–P2 core and Feishu are complete
> and verified. P3 is in progress: `crabui-cli` v1 is implemented and
> pre-release at `0.0.1`, while `crabui-a2ui` and the deferred CLI follow-ups
> remain planned.
> CrabUI is an independent, unofficial Rust implementation of the OpenUI Lang
> standard. It is not affiliated with or endorsed by Thesys Inc. or the OpenUI
> project.

## 1. What CrabUI is

CrabUI is a **headless, transport-agnostic Rust engine for OpenUI Lang**, plus
payload compilers for target surfaces.

Given a component library definition and a stream of OpenUI Lang from a model,
CrabUI:

1. turns the library definition into a system prompt and validates it;
2. parses and evaluates model output (streaming, errors, edits);
3. runs `$state`, forms, actions, queries/mutations as host-driven effects;
4. compiles the evaluated tree into native platform payloads — first
   **Feishu/Lark Card JSON 2.0**, later **standard A2UI v1.0 messages** for
   custom clients.

It is **not** a UI component library, browser/native renderer, chat UI, LLM
provider SDK, Feishu transport, or hosted service.

First host: [cola](https://github.com/SXongin/cola) (Feishu bot). First channel:
Feishu (`crabui-channel-feishu`).

## 2. Decisions already made

- **OpenUI-first, not A2UI-first.** OpenUI supplies the model-facing language
  (OpenUI Lang), library/prompt contract, and channel model that fits server-rendered
  cards. A2UI is a wire protocol aimed at client-side renderers; it has no
  messaging/Feishu renderer (Teams/Slack are still roadmap). For cola's
  Feishu-first product, OpenUI is the right primary path.
- **A2UI is a later output adapter, not a second stack.** Keep one canonical
  representation (OpenUI program / evaluated tree / state) and add
  `crabui-a2ui` later to export standard A2UI v1.0 wire messages for official
  A2UI renderers (React, Flutter, SwiftUI, Compose, …). Do **not** use
  `@openuidev/a2ui`'s Lang-statement profile as a standard-compliance path — it
  is experimental and not compatible with standard A2UI agents out of the box.
- **Independent Rust implementation.** The contract is the OpenUI specification
  (`spec/language.md`, `spec/prompt.md`, `spec/overview.md`) and its conformance
  fixtures. Existing Rust crates (`openui-lang`, `openui`, …) and the OpenUI TS
  implementation are references, not runtime dependencies. If code is copied
  from an MIT implementation, preserve its copyright/license in `NOTICE`.
- **No runtime dependency on the TS fork or Node.** The OpenUI TS Feishu channel
  on `SXongin/openui` branch `feat/channels-feishu` (and upstream issue
  [`thesysdev/openui#1951`](https://github.com/thesysdev/openui/issues/1951))
  is the reference prototype/behavioral spec. CrabUI is a standalone Rust
  implementation; it must not require Node sidecars in production.
- **Crate names are locked:** `crabui` and `crabui-channel-feishu` ship as
  `0.1.0`; `crabui-cli` is implemented and pre-release at `0.0.1` (unified
  `0.1.1` release tracked in [#74](https://github.com/SXongin/crabui/issues/74));
  `crabui-a2ui` remains a `0.0.1` name-reservation placeholder until its own
  milestone.
  Repository: `https://github.com/SXongin/crabui` (MIT).
- **License:** MIT, with attribution to OpenUI/Thesys in `NOTICE` and for
  vendored spec fixtures.
- **No `unsafe`, no async runtime, no HTTP/UI/LLM dependencies in the core.**

## 3. Upstream / downstream

```
UPSTREAM (contract)
  OpenUI spec: language.md, prompt.md, overview.md
  OpenUI conformance fixtures (spec/fixtures/1.0; track newer spec versions)
  Component library definition (LibrarySpec JSON: components, functions, actions)
  Model output stream (OpenUI Lang) + user interactions + tool results
                    │
                    ▼
              ┌──────────────────────────────────────────────┐
              │                 CrabUI                       │
              │                                              │
              │  crabui (core)                               │
              │   library + prompt · parser/streaming/merge  │
              │   evaluator · state/forms/actions            │
              │   Query/Mutation lifecycle → host Effects    │
              │        │                                     │
              │        ├──────────────┬──────────────┐       │
              │        ▼              ▼              ▼       │
              │  crabui-channel-   crabui-a2ui   crabui-cli  │
              │  feishu (payload)  (wire)        (tools)     │
              └────────┬───────────────┬──────────────┘
                       ▼               ▼
DOWNSTREAM (host-owned)
  Feishu Card JSON 2.0 (host sends/patches via Feishu API/CardKit)
  Standard A2UI v1.0 wire (official A2UI renderers on custom clients)
  Host: cola / other Rust apps — model calls, transport, storage, tools/MCP,
        card delivery/ack, auth, persistence
```

**Upstream contracts to implement against**

- `spec/language.md`: grammar, statements, evaluation, streaming, state/forms,
  queries/mutations, actions, incremental editing, errors/recovery, tree
  serialization, limits.
- `spec/prompt.md`: `LibrarySpec`, system prompt generation, message protocol
  (`]]>openui:` markers).
- `spec/fixtures/1.0` (program + interaction cases): conformance suite. Vendor
  with the upstream MIT license and run in `cargo test`. The upstream spec is
  moving (newer 1.1/1.2 additions exist); target `1.0` fixtures first, keep
  changes isolated and tracked.

**Downstream responsibilities (stay in the host)**

- Model invocation and streaming transport.
- Feishu open-API calls, tokens, long-connection events, card callback ack
  (must respond within 3 seconds), CardKit/message updates.
- Message record persistence (`MessageRecord { source, state }`) per message in
  host-owned storage keyed by chat + message id; live sessions stay in memory
  in the host (no store trait or storage implementation in the crate).
- Tool/network execution for Query/Mutation (host provides tool results).
- Observability, telemetry, auth, persistence.

## 4. Crate layout & responsibilities

```
crabui                         # core, pure Rust, headless
crabui-channel-feishu          # Feishu Card JSON 2.0 payload compiler + channel runtime
crabui-a2ui                    # later: standard A2UI v1.0 wire adapter
crabui-cli                     # stateless CLI (binary `crabui`): validate / render / prompt
```

`crabui-channel-feishu` depends on `crabui`. `crabui-cli` depends on both
`crabui` and `crabui-channel-feishu`: `validate` and `prompt` use the Feishu
channel crate for the built-in Feishu library/system prompt, while `render` is
the Feishu card renderer and core parsing/prompt logic comes from `crabui`.
`crabui-a2ui` depends on `crabui`. No circular dependencies.

### 4.1 `crabui` (core)

Suggested module areas (names are a starting point, keep boundaries):

- **library/spec**: parse and validate `LibrarySpec` JSON; component/function/action
  metadata; prop types/order/optionality; JSON Schema export; library
  extension/override rules.
- **prompt**: `generate_system_prompt(library, options)` matching `prompt.md`;
  tool descriptions; bindings/edit options.
- **parser**: lexer, statements, references/hoisting, duplicate-name rules,
  errors; one-shot parse; streaming parser accepting the full text so far;
  incomplete/unresolved/orphan reporting; canonical tree serialization.
- **editing/message**: `merge_statements` incremental edits; `build_message` /
  `parse_message` (`]]>openui:` content/context/attributes/end markers).
- **eval**: values/coercion, operators, member access/pluck, builtins,
  `@Each`, custom functions; evaluate expressions and component props.
- **runtime/state**: `$state` store, reactive bindings, form state and
  validation rules; action plans (`@Set`, `@Reset`, `@Run`, `@ToAssistant`,
  `@OpenUrl`, custom actions).
- **effects/tools**: Query/Mutation lifecycle as host-driven effects; `ToolSpec`
  / tool-provider abstraction; defaults on missing/failed tools. No networking
  in the crate.
- **limits/diagnostics**: bounded program size, nesting depth, evaluation steps
  to defend against untrusted model output; stable error codes/messages
  compatible with the spec.

### 4.2 `crabui-channel-feishu`

The channel runtime (sessions, rendering, callbacks, and `RenderResult` /
`Interaction` / `MessageRecord` vocabulary) starts **inside this crate**.
Extract a shared `crabui-channels` crate only when a second channel actually
lands — avoid premature abstraction.

See [`docs/feishu.md`](feishu.md) for the full Feishu contract, mapping,
callback shapes, limits and streaming notes, and
[`docs/host-integration.md`](host-integration.md) for host responsibilities and
the runnable `crates/crabui-channel-feishu/examples/host_flow.rs` example.

Public API shape (ADR 0006/0008):

- `feishu_library()`, `feishu_profile()`, and `feishu_system_prompt(&PromptOptions)`
  provide the component vocabulary, runtime profile, and model-facing prompt.
- `FeishuConfig` configures tools, custom functions, and limits;
  `FeishuChannel::new(FeishuConfig)` owns the fixed-library runtime.
- `FeishuChannel::open_streaming() -> (FeishuSession, RenderResult)` and
  `FeishuChannel::open_ready(&MessageRecord) -> (FeishuSession, RenderResult)`
  open per-message sessions. `FeishuSession` exposes `push_source`,
  `finish_source`, `replace_source`, `apply_interaction` (with `apply_action`
  and `submit_form` sugar), `dispatch_command`, `snapshot`, and `record`.
- `decode_card_action(&payload, &forms) -> Result<Interaction, CallbackError>`
  normalizes `card.action.trigger` callbacks.
- `validate_feishu(&FeishuCard) -> Result<(), ValidationErrors>` is the separate
  structural gate (duplicate names, nested forms, table/chart/element limits,
  invalid element tags, and so on).
- The host keeps live sessions in memory and persists only
  `MessageRecord { source, state }`; there is no store trait or session cache in
  the crate.

No Feishu HTTP client, secrets, websocket/long connection, timer, or message
store implementation in this crate.

### 4.3 `crabui-a2ui` (later)

Canonical program/evaluated tree → **standard A2UI v1.0** wire messages:

- `createSurface`, `updateComponents`, `updateDataModel`, `deleteSurface`,
  `action`, function-call/response messages.
- Catalog definitions as JSON Schema; server-side resolution of data bindings
  (`@path`) into component props + data model as needed by A2UI renderers.
- Targets official A2UI renderers for custom clients; not a Feishu replacement.
- Trigger: custom-client/native interop or third-party hosting becomes a real
  requirement. Do not start before core + Feishu are solid.

### 4.4 `crabui-cli` (implemented, pre-release `0.0.1`)

The crate name stays locked as `crabui-cli`; the installed binary is named
`crabui`. It is a stateless, offline developer CLI with `clap` v4 derive in the
CLI crate only, structured as `src/lib.rs` plus a thin `src/main.rs`. The v1
milestone ships three subcommands (ADR 0012):

- `crabui validate <SOURCE> [--library <PATH>]` — parse/evaluate one raw `.oui`
  file (or `-` stdin) against the built-in Feishu library (or a validated custom
  `LibrarySpec`) and print the JSON report `{valid, diagnostics, unresolved,
  orphans, incomplete}`; exits `0` only when valid with no error diagnostics,
  unresolved/orphan entries, or incompleteness.
- `crabui render <SOURCE> [--streaming]` — render through the built-in Feishu
  channel (Ready by default, Streaming preview with `--streaming`) and print
  plain Feishu Card JSON 2.0; error diagnostics go to stderr and exit `1` while
  the card is still emitted for inspection.
- `crabui prompt [--library <PATH>] [--tools <FILE>] [options]` — print raw
  system prompt text for the built-in Feishu library (with Feishu/tool rules)
  or a validated custom library (core prompt, no Feishu rules), with paired
  tri-state tool-call/binding flags, positive prompt flags, and strict tools
  JSON input.

Stdout carries only result payloads; stderr carries compiler-style diagnostics
and usage errors; exit codes are `0` success, `1` input/diagnostic/library
failure, `2` CLI usage/conflict error. Limits stay `Limits::default()` with no
override flags. The CLI is strictly payload tooling: no transport, tokens,
sessions, message store, timers, network, or host harness.

Deferred follow-ups: the conformance-fixture runner (`crabui conformance`) is
tracked in [#73](https://github.com/SXongin/crabui/issues/73), and the unified
`0.1.1` release bump/publish is tracked in
[#74](https://github.com/SXongin/crabui/issues/74). See
[`crates/crabui-cli/README.md`](../crates/crabui-cli/README.md) for usage.

## 5. Channel model (platform-agnostic concepts)

A **channel** is a payload layer, not a transport:

- platform component vocabulary + schemas + descriptions (drives both prompt
  and rendering);
- compile a resolved OpenUI tree into native payload (e.g. Feishu card JSON);
- collect `actionMap`, `charts`, `forms`, final `state` snapshot;
- normalize callbacks into a single interaction shape:
  `{ actionId?, value?, patch? }` (button click / control change / batched
  form submit);
- deterministic interaction re-render: apply the decoded interaction through the
  live session, re-evaluate, re-compile — **no model call** (reopen from the
  stored record when the live session was evicted);
- streaming preview: render the accumulating snapshot with implicit closing;
  the host edits the message on a debounce (~500 ms), and previews are quiet
  (no live tool calls, effects, or events).

The engine never stores anything; the host persists `{source, state}` keyed by
message identity (chat id + message id) and delivers/patches payloads.

## 6. Non-goals (do not build in this repo)

- Web/native visual renderers or React/Vue/Svelte/SwiftUI/Compose widgets.
- Chat UI, thread management, streaming adapters for model providers.
- Feishu/IM transport: HTTP clients, token management, long connection,
  webhooks, CardKit client, message/event stores, callback ack service.
- LLM provider SDKs, hosted gateway, autofix/observability cloud, telemetry.
- A2UI client renderer implementation.
- Hardcoded locale copy in the channel; card copy is model-generated, examples
  and tests use English.

## 7. Quality gates & conventions

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `#![forbid(unsafe_code)]` in crates.
- Keep dependencies minimal (expect `serde`/`serde_json`, maybe `thiserror`;
  avoid async runtime, HTTP, UI crates in core).
- Conformance: vendored OpenUI `spec/fixtures/1.0` must pass 100% for
  program-level cases before claiming OpenUI Lang compliance; interaction cases
  as runtime lands.
- Feishu tests: unit tests + golden/schema validation for cards, callbacks,
  forms, limits; translate/extend cases from the TS reference implementation.
- Preserve upstream notices (`NOTICE`, fixture `LICENSE`); README states
  unofficial / not affiliated with Thesys/OpenUI.
- No secrets in repo. Published crate names must not change.

## 8. Roadmap & first tasks

**P0 — foundation engineering (complete in 0.1.0)**

1. Vendor OpenUI spec/overview/prompt/language + `fixtures/1.0` with license
   (target 1.0 baseline).
2. Core types and JSON parsing for `LibrarySpec`; validation and error model.
3. Lexer/parser skeleton + conformance test harness over the vendored fixtures
   (initially failing/xfail list is fine; measure progress).
4. Diagnostics/limits scaffolding; error codes aligned with spec.
5. Feishu crate types (`FeishuCard`, elements) + envelope skeleton + validator.
6. Decide/set up CI basics if desired; keep workspace fmt/clippy/test green.

**P1 — core language (complete in 0.1.0)**

- Complete parser (one-shot + streaming) and evaluator; pass program fixtures.
- State store, bindings, forms/validation, actions/action plans.
- Query/Mutation effects + host tool-result injection; interaction fixtures.
- Prompt generation matching `prompt.md`; `merge_statements`; message protocol.
- Safety limits and fuzz/property tests for untrusted input.

**P2 — Feishu channel (complete in 0.1.0)**

- Component library definitions + renderers for the full Feishu vocabulary
  (see `docs/feishu.md`).
- Payload envelope, validator, `decode_card_action`, session-centric channel
  (`FeishuChannel`, `FeishuSession`, `MessageRecord`, `RenderResult`,
  `apply_interaction`, `apply_action`, `submit_form`).
- Streaming preview; golden tests; real sample program → card JSON.
- Host-facing effects/session boundary documented in
  `docs/host-integration.md` with the runnable
  `crates/crabui-channel-feishu/examples/host_flow.rs` example (no transport
  inside crate).

**P3 — follow-ups (in progress)**

- `crabui-cli` v1 (`validate` / `render` / `prompt`, binary `crabui`) is
  implemented and pre-release at `0.0.1` (ADR 0012); the conformance fixture
  runner is deferred to [#73](https://github.com/SXongin/crabui/issues/73) and
  the unified `0.1.1` release/publish to
  [#74](https://github.com/SXongin/crabui/issues/74).
- `crabui-a2ui` standard A2UI v1.0 adapter remains a `0.0.1` placeholder,
  planned after core + Feishu.
- Extract shared channel traits if/when a second channel (Slack/Teams/…)
  arrives.
- Consider upstreaming/community listing (OpenUI examples catalog lists
  community implementations) after real usage; do not depend on upstream PR
  acceptance for progress.

## 9. Open questions to resolve in implementation

> Resolved during P0–P2; kept here as implementation context. The decisions are
> recorded in the ADRs under `docs/adr/` (0001–0012).

- Clean-room vs porting details/attribution strategy (must preserve MIT
  notices if porting); prefer spec-driven code with fixtures as tests.
- JSON Schema / dynamic prop validation approach in Rust (own types vs schema
  validator crate); keep public dependency footprint small.
- Exact scope/version of OpenUI Lang to target as upstream evolves (1.0
  fixtures baseline vs newer spec additions).
- Whether `crabui` exposes a single facade API or separate modules for
  library/parser/runtime; settle through P1 usage.
- Limits/quotas defaults (program bytes, nesting, steps) and their API.
- Whether/when to reserve additional crate names (`crabui-channels`,
  `crabui-core`, …) — currently only the four crate names (`crabui`,
  `crabui-channel-feishu`, `crabui-a2ui`, `crabui-cli`) are reserved.
