# crabui-cli surface and boundaries

`crabui-cli` ships as a stateless developer tool for validating OpenUI Lang
programs, rendering Feishu Card JSON 2.0, and generating system prompts, with
no transport, host harness, or conformance runner in its first milestone.

## Surface

- The crate name stays locked as `crabui-cli`; the installed binary is named
  `crabui`.
- The first milestone ships three subcommands: `validate`, `render`, and
  `prompt`. A conformance-fixture runner (`conformance`) is deferred to a
  separate issue (#73) because sharing the fixture harness in
  `crates/crabui/tests/common` needs its own design.
- The CLI stays strictly stateless payload tooling: no Feishu HTTP client,
  tokens, long connection, timers, message store, session persistence, or
  network. Host-seam demos remain `examples/host_flow.rs` and
  `docs/host-integration.md`.
- Argument parsing uses `clap` v4 derive in `crabui-cli` only; core and Feishu
  dependencies do not change.
- The crate is structured as `src/lib.rs` plus a thin `src/main.rs`. Integration
  tests spawn the built binary with `std::process::Command` and
  `env!("CARGO_BIN_EXE_crabui")`, with no `assert_cmd` dev-dependency.

## Inputs and library defaults

- `validate` and `render` accept exactly one OpenUI Lang source argument: a
  file path or `-` for stdin. Raw `.oui` source only; message-protocol envelopes
  (`]]>openui:`) remain a host/runtime concern in v1.
- `--library <path>` is always a filesystem path (not stdin). `render` always
  uses the built-in Feishu library. `validate` and `prompt` default to the
  Feishu library and accept `--library` to load and validate a custom
  `LibrarySpec` JSON file.
- Limits use `Limits::default()`; no limit override flags in v1.

## `validate`

- Validates purely by parse/eval against the chosen library; no runtime
  queries or tools.
- Exits `0` only when there are no error diagnostics, `unresolved` and
  `orphans` are empty, and the program is complete; warning-severity
  diagnostics alone do not fail.
- Prints a JSON report to stdout: `{valid, diagnostics, unresolved, orphans,
  incomplete}`.

## `render`

- Prints the plain Feishu card JSON document on stdout, suitable for direct use
  with a card client or `lark-cli`.
- Defaults to Ready mode via `open_ready(&MessageRecord::new(source))`;
  `--streaming` renders the Streaming preview path instead (no finish, no
  effects).
- Diagnostics go to stderr; exit `1` when any error diagnostic is produced,
  while still emitting the card for inspection.

## `prompt`

- Prints raw prompt text on stdout (the text payload is pipe-friendly); errors
  go to stderr. This is the intentional exception to JSON-by-default stdout.
- Without `--library`, calls `feishu_system_prompt(options)`, including the
  Feishu-specific and tool prompt rules. With `--library`, validates the custom
  `LibrarySpec` and calls core `generate_system_prompt(&validated, &options)`
  with no Feishu rules added.
- Exposes paired tri-state flags `--tool-calls` / `--no-tool-calls` and
  `--bindings` / `--no-bindings` (conflicts rejected; omission stays `None`),
  plus positive flags `--builtin-functions`, `--edit-mode`, and `--inline-mode`.
- `--tools <file>` accepts a JSON array of objects with required `name` and
  optional snake_case `description`, `input_schema`, `output_schema`, and
  `annotations`, mapped 1:1 to `ToolDescriptor` builders; unknown fields are
  rejected. Preamble, examples, tool examples, and additional rules are not
  exposed in v1.

## Output and error contract

- Result payloads go to stdout (JSON except `prompt`); diagnostics and errors go
  to stderr as human-readable compiler-style lines with stable code, location
  when present, message, and hint.
- Exit codes: `0` success, `1` input/diagnostic/library failure, `2` CLI usage
  or conflicting-flag error.

## Release and verification

- This milestone lands code and docs only: `crabui-cli` stays versioned
  `0.0.1` and `release.yml` is untouched. Docs describe the CLI as implemented
  and pre-release at `0.0.1`. A separate release issue (#74) covers the
  eventual unified `0.1.1` bump, adding `crabui-cli` to the Trusted Publishing
  workflow, and refreshing ADR 0011/README/CONTRIBUTING.
- `.agents/skills/verify-crabui/` is updated in this milestone: the
  `cli-placeholder` recipe is replaced by real Tier 1 recipes for
  `crabui validate`, `crabui render`, and `crabui prompt`, using the new binary
  name and isolated run/evidence rules (companion ticket #80).

## Considered Options

- Including a `conformance` subcommand in v1: rejected for the first milestone;
  duplicating or extracting the test harness needs its own design.
- A std-only argument parser: rejected in favor of `clap` v4 derive for reliable
  help/usage/error handling in the CLI crate only.
- Always requiring `--library`: rejected; Feishu defaults make the CLI useful
  out of the box while `--library` supports custom specs.
- JSON stdout for every command including `prompt`: rejected; raw prompt text
  composes better with shells and model hosts.
- Envelope JSON for `render`: rejected; plain Card JSON is directly consumable,
  and a full result envelope can be added later if needed.
