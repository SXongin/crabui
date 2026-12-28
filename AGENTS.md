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

- Crate names: `crabui` and `crabui-channel-feishu` (published as `0.1.0`),
  plus `crabui-a2ui` (remains a `0.0.1` name-reservation placeholder until its
  milestone) and `crabui-cli` (implemented and pre-release at `0.0.1`; unified
  `0.1.1` release tracked in #74). Do not rename.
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
- Sourcing & attribution (see ADR 0002): spec/fixture-driven clean-room is the
  default; narrow, documented ports are allowed where spec + fixtures are
  silent. `SXongin/openui` branch `feat/channels-feishu` is first-party —
  re-implement/translate freely, no fork attribution needed. Only copied or
  closely translated expression from official Thesys/OpenUI or other
  third-party sources requires attribution: standing `NOTICE` lines, a short
  origin+commit header comment on the affected file, and the upstream
  `LICENSE` + `UPSTREAM.md` for vendored snapshots. PR review must confirm
  headers/NOTICE for any ported expression; no custom CI guard for v0.1.0.
- Do not build web/native visual renderers or a chat UI in this repo.
- Don't start `crabui-a2ui` before core + Feishu are solid; when built, emit
  **standard** A2UI v1.0 wire messages (not `@openuidev/a2ui`'s Lang-statement
  profile).

## Layout

```
crates/crabui                  # core: library/prompt, parser/eval/runtime, effects
crates/crabui-channel-feishu   # Feishu registry/channel runtime + Card JSON 2.0
crates/crabui-a2ui             # 0.0.1 placeholder — later wire adapter
crates/crabui-cli              # stateless CLI (binary `crabui`) — validate/render/prompt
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

Required CI adds `--locked`, stable `--all-features` tests, a full Rust 1.85.0
MSRV test job, `cargo deny check`, and the cola-mirrored linear-history
ruleset with Codex review approval; see ADR 0010.

Real-binary verification (`#verify`) dispatches the small-model `verifier`
sub-agent to drive the `.agents/skills/verify-crabui/` map; the orchestrating
session does not drive the map directly. When no feature recipe matches a
concrete requested check, dispatch a change-specific scope rather than
weakening the check. Tier 0 stays the workspace checks above.

Release state: v0.1.0 ships `crabui` and `crabui-channel-feishu` against the
vendored OpenUI 1.0 snapshot under `tests/fixtures/openui/1.0/` (with upstream
MIT license and `UPSTREAM.md` provenance). `crabui-cli` ships implemented at
`0.0.1` pre-release (see ADR 0012; conformance runner deferred to #73, unified
`0.1.1` release/publish in #74). `crabui-a2ui` stays an explicit `0.0.1`
placeholder until P3. See ADR 0011 for the release process and pre-1.0
compatibility policy.

## Context / references

- OpenUI upstream: https://github.com/thesysdev/openui
- Feishu reference prototype: `SXongin/openui` branch `feat/channels-feishu`
  (commit `7c49a04d5`, issue thesysdev/openui#1951) — behavioral reference only.
- First host: cola (https://github.com/SXongin/cola) — do not add cola code or
  cola-specific transport types here.

## Agent skills

### Issue tracker

Issues and specs are tracked as GitHub issues in `SXongin/crabui` via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Defaults kept: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context layout (`GLOSSARY.md` + `docs/adr/` at repo root). See `docs/agents/domain.md`.
