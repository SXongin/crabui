# Parser, streaming, and incremental editing architecture

> **Amendment (2026-12-27) — Spec 2 pure language core landed:** Spec 2 (#22)
> landed the pure parser/evaluator stack in code as separated modules: public
> `value` (finite `Value`/`Number`/`Object`), `serialize`, and `validation`,
> plus private `parser` modules `source` (preparation), `lexer`, `boundary`
> (shared statement scanner), `syntax` (span-carrying AST), `validate`
> (library-aware analysis/validation), `eval`/`builtins`/`ops`/`custom`/
> `evaluated` (pure evaluation and evaluated-tree vocabulary), `stream`
> (`StreamParser`), and `editing` (`merge_statements`). This Spec 2 core
> supplies the pure language layer consumed by the Spec 3 runtime; stateful
> runtime, session, form, and host-effect work remain in Spec 3.

CrabUI's OpenUI 1.0 parser is a stack of four pure internal layers — message
protocol, source preparation, syntax, and analysis — behind one convenience
entry point, with no parser-generator or runtime dependency. The message
module implements prompt.md §7 (`]]>openui:` sections, last-content-wins,
streaming marker holdback, raw `Option<String>` context, and `build_message`).
Source preparation follows language.md §1.2 (fence extraction, comment
stripping, trimming). Syntax uses a hand-written on-demand lexer cursor with
byte spans and an owned, span-carrying syntax AST that preserves statement
order, duplicates, and raw positional arguments; analysis maps calls to the
Validated library, runs literal checks, builds the last-definition-wins map,
and computes references/hoisting, cycle-closing unresolved refs, orphans,
fallback entry, and `no-root`. Batch parse, streaming, and edit merge share one
statement-boundary scanner so their boundaries agree byte for byte, and the
streaming parser is a stateful `push`/`finish` machine that caches completed
statements, reparses only the pending tail with implicit closing, resets when
the prepared prefix changes, and on finish equals a batch parse. Streaming
diagnostics are staged per language.md §8.2/§8.3: scalar checks on completed
statements surface during the stream, pending-tail failures stay suppressed,
and enum checks/`no-root`/final errors wait for finish. `merge_statements` is
a span-preserving text merge over the shared scanner: replace matching names
in place, append new names in patch order, treat a top-level literal
`name = null` in a patch as deletion, and garbage-collect unreachable value
statements only when a `root` statement exists while always keeping state
declarations. Round-trip serialization (language.md §9.2) is a separate
`serialize` module over the evaluated tree and Validated library, not a parser
output. Implementation-defined 1.0 corners: trailing tokens after a complete
expression and dangling-exponent numbers drop the statement without a
non-spec error; truncated `\u` escapes stay literal until completed. A fatal
`parse-failed` fires only when non-empty prepared text yields zero valid
statements; an empty prepared result is an empty program with no error.
Rust-specific constraints: public APIs use owned AST/snapshot types and `&str`
inputs, spans are UTF-8-boundary byte ranges, parsing/traversal has an explicit
depth cap and no input-driven panics, streaming `finish` consumes the parser,
linking uses ordered indices rather than cyclic pointers, recoverable content
errors are returned as diagnostics rather than `Result`, and deterministic
ordering is preserved in analysis output.

## Considered Options

- Monolithic parser vs four pure layers: rejected the monolith because message
  extraction, source preparation, syntax, and library-aware analysis have
  distinct contracts and fixture responsibilities.
- Pre-tokenizing the full input or a parser generator: rejected for streaming
  tail reparsing, dependency weight, and spec-specific statement/remark rules.
- Schema-typed AST during parse or arena AST: rejected; raw syntax AST with
  spans keeps diagnostics and recovery honest, and an arena is unnecessary
  until profiling demands it.
- Stateless full-text reparse per chunk or callback stream API: rejected in
  favor of cached completed statements with snapshot reconciliation per §4.
- Linking during evaluation vs a separate pure pass: rejected; entry/orphan
  metadata and cycle resolution are parser-side conformance concerns.
- AST merge + canonical reserialization vs span-preserving text merge:
  rejected reserialization because edit patches should keep untouched source
  formatting and preserve the spec's text-level merge semantics.
