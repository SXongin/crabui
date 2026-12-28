# crabui-cli

Stateless command-line tools for validating OpenUI Lang programs, rendering
Feishu Card JSON 2.0, and generating system prompts.

Part of [CrabUI](../../README.md). The crate name stays locked as `crabui-cli`
and the installed binary is named `crabui`. The CLI is implemented and
pre-release at `0.0.1`; the unified `0.1.1` release and publish is tracked in
[#74](https://github.com/SXongin/crabui/issues/74).

The CLI is offline and stateless: it reads only its arguments, stdin, and
explicitly named files, writes result payloads to stdout and diagnostics/errors
to stderr, and never calls the network, uses Feishu tokens, writes state, or
runs a message store. See
[ADR 0012](../../docs/adr/0012-crabui-cli-surface-and-boundaries.md) for the
surface and boundary decisions.

## Install

Until the `0.1.1` publish ([#74](https://github.com/SXongin/crabui/issues/74)),
build from the workspace:

```bash
cargo install --path crates/crabui-cli
# or run without installing:
cargo run -p crabui-cli -- --help
```

After publishing, `cargo install crabui-cli` installs the `crabui` binary.
`crabui --help`, `crabui <command> --help`, and `crabui --version` print to
stdout and exit `0`.

## Commands

### `crabui validate <SOURCE> [--library <PATH>]`

Parses and evaluates one raw OpenUI Lang `.oui` source file (or `-` for stdin)
against the built-in Feishu library by default, or a validated custom
`LibrarySpec` JSON file with `--library`. `--library` is always a filesystem
path, not stdin. Validation uses `Limits::default()` and performs no runtime
queries or tool calls.

Prints a JSON report to stdout:

```json
{
  "valid": true,
  "diagnostics": [],
  "unresolved": [],
  "orphans": [],
  "incomplete": false
}
```

`valid` is `true` only when there are no non-warning diagnostics, no unresolved
references or orphan statements, and the program is complete. Warning-only
diagnostics do not fail. Exits `0` when valid and `1` when invalid; input and
library failures print compiler-style errors to stderr and exit `1`.

```bash
crabui validate program.oui
crabui validate - < program.oui
crabui validate program.oui --library custom-library.json
```

### `crabui render <SOURCE> [--streaming]`

Always uses the built-in Feishu library and `FeishuChannel` with default
`FeishuConfig`. Ready mode is the default (`open_ready` on a fresh
`MessageRecord`); `--streaming` renders the Streaming preview path
(`push_source` without finishing or running tools/effects).

Prints the plain Feishu Card JSON 2.0 document to stdout, suitable for direct
use with a card client or `lark-cli`. Diagnostics go to stderr: any error
diagnostic makes the exit code `1` while the card is still emitted on stdout
for inspection; warning-only diagnostics exit `0`.

```bash
crabui render program.oui
crabui render --streaming - < program.oui
```

### `crabui prompt [OPTIONS]`

Prints raw system prompt text to stdout with no JSON wrapper. Without
`--library`, generates the built-in Feishu prompt via `feishu_system_prompt`,
including the Feishu-specific and tool prompt rules. With `--library <PATH>`,
validates the custom `LibrarySpec` and generates the core prompt via
`generate_system_prompt` with no Feishu rules added.

Options:

- `--library <PATH>` — custom `LibrarySpec` JSON file; defaults to the built-in
  Feishu library.
- `--tools <FILE>` — strict JSON array of tool descriptor objects. Each object
  requires `name` and accepts optional snake_case `description`, `input_schema`,
  `output_schema`, and `annotations`, mapped 1:1 to `ToolDescriptor` builders.
  Unknown fields, wrong types, and `null` optional fields are rejected with
  exit `1`.
- `--tool-calls` / `--no-tool-calls` — paired tri-state tool-call guidance;
  omitting both leaves the default automatic behavior.
- `--bindings` / `--no-bindings` — paired tri-state state-binding guidance.
- `--builtin-functions`, `--edit-mode`, `--inline-mode` — positive prompt
  options.

Supplying both sides of a paired flag is a usage error (exit `2`). Preamble,
examples, tool examples, and additional-rules flags are not exposed in v1.

```bash
crabui prompt
crabui prompt --tool-calls --tools tools.json
crabui prompt --library custom-library.json --no-bindings --edit-mode
```

## Input and output contract

- Source input is exactly one argument: a filesystem path or `-` for stdin.
  Only raw OpenUI Lang `.oui` source is accepted; message-protocol envelopes
  (`]]>openui:`) remain a host/runtime concern.
- `--library` and `--tools` are always filesystem paths; `-` is never stdin for
  them.
- Limits use `Limits::default()`; v1 has no limit override flags.
- **stdout** carries only the result payload: the validation JSON report,
  Feishu card JSON, or raw prompt text.
- **stderr** carries usage errors and human-readable compiler-style diagnostics
  with a stable code, location when present, message, and hint.
- **Exit codes:** `0` success, `1` input/diagnostic/library/tools/output
  failure, `2` CLI usage or conflicting-flag error.

## Deferred work

- A conformance fixture runner (`crabui conformance`) is tracked in
  [#73](https://github.com/SXongin/crabui/issues/73).
- The unified `0.1.1` release bump, Trusted Publishing workflow update, and
  published crate metadata refresh are tracked in
  [#74](https://github.com/SXongin/crabui/issues/74).

CrabUI is unofficial and not affiliated with Thesys Inc. or the OpenUI project.
