# Testing, conformance, and fixture strategy

> **Amendment (2026-12-27) — active interaction fixture runner:** The public-API
> conformance harness in `crates/crabui/tests/conformance.rs` now replays
> `interactions.json` for all 12 vendored interaction fixtures (actions 001,
> 002, 003, 004, 006, 007, 008, 009, 010 and state 002, 003, 004) through
> `Runtime`/`Session` with `RuntimeProfile::reference()` and a scripted host
> loop. `{click}` maps to `Command::TriggerAction`, `{type: [id, text]}` to
> `Command::FieldChange`, and `{tool, result}` to scripted
> `Command::ResolveTool` outcomes including pre-mount configuration; initial
> and dependency-triggered tool effects are resolved through the host loop.
> Emitted tool calls are recorded for `expected.toolCalls` with consecutive
> identical calls collapsed; expected events compare only their listed keys
> with `formName: null` meaning absent/null; expected state compares key-by-key;
> expected tool calls compare in order. All 12 fixtures pass with the strict
> `tests/conformance/openui-1.0-xfail.json` manifest empty, and the interaction
> runner is part of each area's conformance outcome.

CrabUI v0.1.0 is verified through the vendored OpenUI 1.0 contract, checked-in
Feishu goldens and first-party reference scenarios, deterministic property
tests, and out-of-band fuzzing. All test data is checked-in, offline,
deterministic, English synthetic text, and the vendored OpenUI snapshot under
`tests/fixtures/openui/1.0/` stays verbatim and read-only.

## Conformance suite and progress tracking

- The OpenUI 1.0 conformance suite lives in `crates/crabui/tests/` and runs
  through the public crate API against the repo-root `tests/fixtures/openui/1.0/`
  snapshot; shared harness helpers go in `tests/common/mod.rs`.
- Cases map to one `#[test]` per fixture area (`actions`, `editing`, `entry`,
  `errors`, `evaluation`, `grammar`, `state`, `streaming`); each area test
  iterates its cases and reports every mismatch instead of stopping at the
  first failure. No build script or proc macro generates tests.
- Known failures are tracked in `tests/conformance/openui-1.0-xfail.json`,
  outside the vendored snapshot: an object keyed by fixture id with required
  `reason` and target `milestone` and optional `issue`. The check is strict —
  an xfailed fixture that now passes or an id that no longer exists fails the
  suite.
- Interaction fixtures run through a core fixture runner with the ADR 0005
  reference runtime profile: `interactions.json` entries map to core runtime
  commands/effects and the runner compares emitted host events and final
  state, with no card renderer involved.

## Conformance milestones

- **P0**: the harness runs all 59 vendored cases with strict xfail handling;
  zero unexpected results.
- **P1 exit**: 100% program conformance — every case's `expected.json` matches
  (including streaming equal to batch across arbitrary chunkings) — and
  interaction fixtures pass via the core fixture runner. "OpenUI 1.0
  conformant" may be claimed only from here, and no 1.1 claim is made.
- **v0.1.0**: P1 conformance stays green with an empty xfail manifest, plus the
  Feishu, prompt, and property suites green.

Prompt generation has no upstream 1.0 fixtures, so it uses checked-in golden
system prompts for the vendored `library.json` and the Feishu library alongside
structural assertions (sections, schema/signatures, no locale copy). These are
local goldens, not upstream conformance.

## Feishu tests

- Golden cards, forms, and callbacks are checked-in JSON files under
  `crates/crabui-channel-feishu/tests/golden/`; tests compare normalized JSON
  values (exact canonical text where array ordering is semantic). No snapshot
  crate (`insta`) is added.
- Every golden is validated with `validate_feishu`; the crate's own validator
  is the structural gate, with targeted field assertions where needed. No
  official Card JSON 2.0 JSON Schemas are vendored or evaluated.
- All applicable scenarios from the first-party reference tests (`feishu`,
  `interaction`, `engine`, `golden`, `schema`) are rewritten as Rust tests in
  the full applicable matrix, then extended for ADR 0008 behavior (validator,
  fallbacks, name collisions, malformed interactions). The reference is
  first-party so no fork attribution is needed.

## Test organization, properties, and fuzzing

- Tests use inline `#[cfg(test)]` modules for private internals and pure
  helpers, and black-box tests under each crate's `tests/` directory with
  per-crate `tests/common/mod.rs` helpers; no separate test-support crate.
  The gate is plain `cargo test --workspace`, with no nextest or coverage
  threshold for v0.1.0.
- Property tests use `proptest` as a dev-dependency in normal `cargo test`.
  Fuzz targets use `cargo-fuzz` under `fuzz/` for manual and scheduled smoke
  runs only; required CI stays stable/MSRV deterministic. Minimized
  regressions are committed as normal tests or corpus seeds.
- Targets cover untrusted-input surfaces: one-shot and streaming parser,
  `merge_statements`/`apply_edit`, source and message-protocol preparation,
  LibrarySpec JSON parsing/validation, limits enforcement, Feishu callback
  decoding, `validate_feishu`, and card rendering over arbitrary inputs.
  Invariants: no panics, batch equals joined-stream parsing, well-formed
  limits/diagnostics, and total validator/decoder results.

## Considered Options

- In-crate conformance unit tests or a separate conformance crate: rejected
  in favor of public-API integration tests inside `crabui`; simpler and tests
  the published surface.
- Per-case generated tests: rejected because a checked-in registry must stay
  in sync with the vendored snapshot, while per-area tests report all
  failures without build-time codegen.
- `insta` snapshots: rejected to avoid an extra dev tool and review workflow;
  checked-in JSON goldens with the existing `serde_json` dependency suffice.
- Vendoring official Feishu JSON Schemas: rejected; `validate_feishu` is the
  maintainable structural gate and avoids extra vendored data/dependencies.
- `nextest` or a coverage gate: rejected for v0.1.0 as extra tooling not
  justified yet (aligned with the CI tooling research).
