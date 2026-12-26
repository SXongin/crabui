# Coding Standards

How code in this repo is written and verified. The `/code-review` Standards
axis reads this file, so keep it in sync with `AGENTS.md`, `docs/design.md`,
and the ADRs.

## Read first

`AGENTS.md` (locked decisions), `docs/design.md` (architecture and
boundaries), `docs/feishu.md` (Feishu channel contract), `GLOSSARY.md`
(vocabulary), and the relevant `docs/adr/` records.

## Toolchain and verification gates

Rust edition 2024, MSRV `rust-version = "1.85"` (first toolchain supporting
edition 2024; CI verifies it). CI selects `stable` and `1.85.0` explicitly;
there is no `rust-toolchain.toml`.

The single verification loop is in `CONTRIBUTING.md` ("Verification loop"):

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `cargo test --workspace --all-features --locked`
- Rust 1.85.0: `cargo test --workspace --locked`
- `cargo deny check`

Linting means zero warnings (`-D warnings`). `missing_docs = "deny"` is enabled
on the published crates, so undocumented public items fail `Check`. Real-binary
checks use the `#verify` flow (`.agents/skills/verify-crabui/`), dispatched
through the `verifier` sub-agent when a recipe applies.

## Rust, safety, and dependencies

- `#![forbid(unsafe_code)]`: no `unsafe` anywhere.
- Keep the core headless and pure. No HTTP/Feishu transport, LLM client,
  storage service, async runtime, or UI framework in `crabui`.
- Channels compile payloads; they are not transports. The host owns model calls,
  Feishu API/tokens/connection, message store, callback ack, and delivery.
- Never add a Node sidecar or depend on the OpenUI TS fork at runtime. Existing
  Rust crates and OpenUI TS are references, not runtime dependencies.
- Dependencies stay minimal (ADR 0010): expected runtime dependencies are
  `serde`, `serde_json` (`preserve_order`/`indexmap`), `serde_path_to_error`, a
  pinned Unicode collation crate, and a safe regex engine; `proptest` is the
  main dev-dependency. Do not add `thiserror`/`anyhow`/`eyre` (ADR 0007).
- `deny.toml` enforces advisories (deny vulnerabilities), the license allowlist,
  crates.io-only sources, no wildcard version requirements, and warns on
  multiple versions. Adding a dependency requires review confirming necessity,
  MSRV compatibility, license/source compliance, and core boundaries.
- Error model: recoverable failures are one opaque `Diagnostic`
  (`crabui::diagnostics`) with stable open string codes in
  `crabui::diagnostics::codes`; messages and hints are deterministic English,
  not word-for-word frozen. Public error structs hand-implement `Display`,
  `Error`, and `Debug`.
- Safety limits live in `crabui::limits::Limits`; `0` disables a limit.
- No hardcoded Chinese/locale copy in library code; tests and examples use
  English.
- Crate names are locked: `crabui`, `crabui-channel-feishu`, `crabui-a2ui`,
  `crabui-cli`. Do not rename them. `crabui-a2ui` stays deferred until core +
  Feishu are solid and emits standard A2UI v1.0 wire messages (not
  `@openuidev/a2ui`'s Lang-statement profile).

## Documentation and rustdoc

- Published public API carries crate-level rustdoc with runnable doc examples
  where valuable; `missing_docs` is denied on `crabui` and
  `crabui-channel-feishu`, and both set `[package.metadata.docs.rs]
  all-features = true` (ADR 0011).
- The release PR and release workflow run
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`.
- Keep repo docs in `docs/design.md`, `docs/feishu.md`, `docs/adr/`, and
  `GLOSSARY.md`; no mdbook or GitHub Pages site for v0.1.0.
- Use `GLOSSARY.md` terms; do not drift to synonyms the glossary explicitly
  avoids.

## Tests

- Plain `cargo test`; no nextest and no coverage threshold for v0.1.0.
- Conformance tests live in `crates/crabui/tests/`, driven by checked-in
  fixtures; the vendored OpenUI 1.0 snapshot under `tests/fixtures/openui/1.0/`
  stays verbatim and read-only. Known failures live in the strict
  `tests/conformance/openui-1.0-xfail.json` manifest (ADR 0009).
- Feishu goldens are checked-in JSON under
  `crates/crabui-channel-feishu/tests/golden/` and validated with
  `validate_feishu`; no `insta` snapshot crate.
- All test data is offline, deterministic, and English synthetic text.
- Property tests use `proptest` as a normal dev-dependency; `cargo fuzz` is
  manual/smoke only and is not a release blocker or required CI gate.

## Sourcing and attribution

Per ADR 0002, spec/fixture-driven clean-room implementation is the default, and
narrow documented ports are allowed only where spec + fixtures are silent.
Copied or closely translated third-party expression needs a `NOTICE` entry, a
short origin-and-commit header comment on the affected file, and the upstream
`LICENSE` + `UPSTREAM.md` inside vendored snapshots. `SXongin/openui` branch
`feat/channels-feishu` is first-party and needs no fork attribution.

## Commits and PRs

Follow `CONTRIBUTING.md`: Conventional Commits (`<type>(<scope>)?: <subject>`,
subject <= 72 chars), an issue reference on every PR, rebase-only linear
history, and the agent `Co-authored-by:` trailer. Agents never merge; the
maintainer gives the go-ahead, except under a merge grant the user records in a
spec's `## Landing` section naming the tickets it covers (ADR 0011 amendment).
No CrabUI spec records a merge grant today: integration mode is the default,
and without one every ticket stops at its green PR.

## ADRs and glossary

- Record hard-to-reverse decisions as new ADRs in `docs/adr/` and surface
  conflicts with existing ADRs rather than silently overriding them.
- Accepted ADR bodies are append-only: add an amendment banner and optional
  trailing section, never rewrite existing text (except factual typos, links,
  numbers, and `Status:` lines).
- Use and update `GLOSSARY.md`; when a concept is missing, prefer existing
  vocabulary or resolve the gap rather than inventing synonyms.
