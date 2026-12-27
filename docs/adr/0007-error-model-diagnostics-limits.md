# Error model, diagnostics, and safety limits

> **Amendment (2026-12-27) — stack-safety ceiling for nesting and traversal:**
> An inherent fixed stack-safety ceiling caps parser nesting,
> statement-reference traversal, and evaluator recursion so untrusted input
> cannot overflow the stack (`parse-exception` containment cannot catch stack
> overflow). Setting `max_nesting_depth` to `0` disables the host-configured
> nesting limit, but the ceiling still applies; configuring a value above the
> ceiling clamps the effective bound to the ceiling. Exceeding the enforced
> bound drops the offending statement with a non-fatal `limit-exceeded`
> carrying its statementId, and the diagnostic reports the effective enforced
> bound (the configured limit when below the ceiling, or the stack-safety
> ceiling when the configured limit is `0` or above it). This amends the
> "`0` disables that limit" wording below; the configurable limit still
> disables the host-selected bound as stated.

CrabUI reports recoverable OpenUI 1.0 failures as a single opaque `Diagnostic`
value (`crabui::diagnostics`) carrying read-only accessors (`source()`,
`code()`, `statement_id()`, `component()`, `path()`, `message()`, `hint()`,
`tool_name()`, `severity()`, `span()`) and `Clone + Debug + PartialEq + Eq`.
`Serialize` emits exactly the language.md §8.3 wire error object, omitting
absent optional fields; Rust-side `Span` metadata is never serialized.
`DiagnosticSource` is a public enum `{ Parser, Runtime, Query, Mutation }`.
ADR 0008 adds a minimal public constructor for channel use (source, code,
message, optional path/statement/component/hint/tool-name) so channels can
emit diagnostics such as `runtime-error`/`render-error` without exposing
mutable internals. Codes are open stable strings with spelled-out constants in
`crabui::diagnostics::codes`, not a closed enum, so new codes are additive.
The catalog adopts every language.md §8.2 code verbatim (`unknown-component`,
`missing-required`, `null-required`, `type-mismatch`, `excess-args`,
`inline-reserved`, `unknown-function`, `no-root`, `parse-failed`,
`parse-exception`, `runtime-error`, `render-error`, `tool-not-found`,
`tool-error`, `mcp-error`) and adds only Rust-specific `limit-exceeded` and
`validation-failed`. `ToolOutcome::Error { code, message }` maps host code
`mcp-error` to `mcp-error` and everything else to `tool-error`, preserving the
host message verbatim. Codes are the semver-protected API; messages and hints
are deterministic English strings following §8.3 (`Signature: Name(prop*, opt)`
and available-name hints for unknown component/function/tool) but are not
word-for-word frozen. `severity: "warning"` is emitted only for non-fatal
`no-root`; all other diagnostics omit it.

Form field validation stays out of the error-code namespace: form-field views
expose typed `ValidationIssue { field, rule, message }` entries using the
canonical rules (`required`, `email`, `url`, `numeric`, `minLength`,
`maxLength`, `min`, `max`, `pattern`); malformed rule values are ignored and
an uncompilable or oversized pattern fails the field safely. Rejected
form-scoped interactions emit one Diagnostic with code `validation-failed`
(source Runtime, form instance path, hint naming failing fields); no
per-field Diagnostic is emitted on every render.

No error dependency is used: no `thiserror`, `anyhow`, or `eyre`. Public error
structs (`SpecError`/`SpecErrors`, `ConfigError`, `CallbackError`,
`ValidationErrors`) hand-implement `Display`, `Error`, and `Debug`; internal
failures are plain data/enums; `Diagnostic` is data, not `std::error::Error`.

Safety limits live in `crabui::limits::Limits` (`#[non_exhaustive]`,
`Clone + Debug + PartialEq`, `Default`) with builders `with_max_source_bytes`,
`with_max_statements`, `with_max_nesting_depth`, `with_max_eval_steps`, and
`with_max_regex_pattern_bytes`; `0` disables that limit. Defaults:
262_144 source bytes (256 KiB), 4_096 statements, nesting depth 64, 100_000
evaluation steps per revision, and 1_024 regex-pattern bytes. The same type
configures `parse_with`, `StreamParser::with_limits`, `RuntimeConfig.limits`,
and `FeishuConfig.limits`. There are no time-based limits or limits on
custom-function outputs (host-owned).

Limit recovery is layered: source-byte and statement-count overflow is fatal
(`limit-exceeded`, no usable tree), and a streaming parser latches into a
limit-reached state that ignores further input so `finish` matches batch.
Nesting-depth overflow is checked before descending and drops only the
offending statement with a non-fatal `limit-exceeded` carrying its
statementId. Evaluation-step overflow aborts that revision atomically: it
emits `limit-exceeded`, renders nothing for that revision (no partial tree),
keeps persisted state, and a later `replace_source` can recover. Oversized
regex patterns follow the invalid-pattern field path instead of a global
limit. Checks happen before recursion and allocation where possible.

`RuntimeSnapshot::diagnostics()` returns the full current list in
deterministic pipeline order (parse diagnostics in statement/source order,
then runtime diagnostics in evaluation order, tie-breaking by path then code);
ordered-list equality defines change. `RuntimeOutcome::diagnostics` carries
only diagnostics newly added or changed in that revision, never removals. The
core performs no wire-frame dedupe or event sequencing: the host compares full
snapshot lists and applies §8.3 rules (clear at stream start, emit the list
only when it changes at stream end/after renders, emit an empty list to signal
recovery), serializing `Diagnostic` directly.

## Considered Options

- Closed `DiagnosticCode` enum: rejected so new channel/extension codes are
  additive instead of semver-breaking.
- Per-field validation diagnostics or rule names as Diagnostic codes: rejected
  to keep form validation out of the OpenUI error-code namespace; a single
  `validation-failed` diagnostic explains a rejected interaction.
- `thiserror`/`anyhow` error crates: rejected under the minimal-dependency
  baseline; hand-written impls cover the small public error surface.
- `Option<NonZeroUsize>` limits or all-fatal/all-non-fatal violation handling:
  rejected; `0` disabling and layered recovery keep security bounds strict by
  default while matching the spec's smallest-unit recovery ethos.
- Core-emitted wire error frames or full-list outcomes: rejected; the core
  exposes complete snapshot state plus per-revision deltas, and the host owns
  transport-level deduplication per §8.3.
