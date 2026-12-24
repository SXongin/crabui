# AGENTS.md — CrabUI

CrabUI is a **headless, transport-agnostic Rust engine for OpenUI Lang** plus
native surface compilers. First channel: Feishu/Lark Card JSON 2.0; future:
standard A2UI v1.0 wire adapter. Unofficial, not affiliated with Thesys Inc. or
the OpenUI project.

Read these before coding:

- `docs/design.md` — agreed design, boundaries, crate layout, quality gates, roadmap.
- `docs/feishu.md` — Feishu Card JSON 2.0 mapping, interaction model, limits, streaming.
- `README.md` — published crate names and status.

## Locked decisions

- Crate names (already published as `0.0.1` placeholders): `crabui`,
  `crabui-channel-feishu`, `crabui-a2ui`, `crabui-cli`. Do not rename.
- Repository: `https://github.com/SXongin/crabui`; license MIT; keep upstream
  attribution in `NOTICE` for anything derived from OpenUI (MIT, Thesys Inc.).
- Contract = OpenUI spec (`language.md`, `prompt.md`, `overview.md`) +
  conformance fixtures (`spec/fixtures/1.0`). Independent Rust implementation;
  existing Rust crates and OpenUI TS are references, not runtime dependencies.
  Never add a Node sidecar or depend on the TS fork at runtime.
- No `unsafe` (`#![forbid(unsafe_code)]`).
- Keep the core headless and pure: no HTTP/Feishu transport, no LLM client, no
  storage service, no async runtime, no UI framework in `crabui`.
- Channels are payload compilers, not transports. Host owns model calls,
  Feishu API/tokens/connection, message store, callback ack, delivery.
- No hardcoded Chinese/locale copy in library code; tests/examples use English.
- Do not build web/native visual renderers or a chat UI in this repo.
- Don't start `crabui-a2ui` before core + Feishu are solid; when built, emit
  **standard** A2UI v1.0 wire messages (not `@openuidev/a2ui`'s Lang-statement
  profile).

## Layout

```
crates/crabui                  # core: library/prompt, parser/eval/runtime, effects
crates/crabui-channel-feishu   # Feishu registry/channel runtime + Card JSON 2.0
crates/crabui-a2ui             # placeholder — later wire adapter
crates/crabui-cli              # placeholder — later CLI
docs/design.md, docs/feishu.md # agreed plan/reference
```

Channel engine/walker/`RenderResult`/`Interaction`/`MessageStore` concepts
start inside `crabui-channel-feishu`; extract a shared `crabui-channels` crate
only when a second channel actually lands.

## Verify

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

P0 foundation notes: vendor OpenUI `spec/language.md`, `spec/prompt.md`,
`spec/overview.md` and `spec/fixtures/1.0` (with upstream MIT license) under
tests/fixtures (or docs/spec) and wire a conformance test harness; start with
`LibrarySpec` types/validation + parser skeleton + Feishu card envelope/validator.
Keep `0.0.1` placeholders published on crates.io; publish real code as a new
version (e.g. `0.1.0`) when ready.

## Context / references

- OpenUI upstream: https://github.com/thesysdev/openui
- Feishu reference prototype: `SXongin/openui` branch `feat/channels-feishu`
  (commit `7c49a04d5`, issue thesysdev/openui#1951) — behavioral reference only.
- First host: cola (https://github.com/SXongin/cola) — do not add cola code or
  cola-specific transport types here.
