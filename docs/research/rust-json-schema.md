# Research: Rust JSON Schema and validation library options

Date: 2026-12-24
Ticket: Research: Rust JSON Schema and validation library options
Sources: crates.io API (official registry metadata), docs.rs, project repositories.

## Constraints from CrabUI

- `crabui` core: edition 2024, MSRV 1.85 (`Cargo.toml`), no `unsafe`, no async runtime, no HTTP/UI/LLM deps; quality gates `cargo test --workspace`, clippy `-D warnings`, minimal dependency footprint expected (`serde`/`serde_json`, maybe `thiserror`).
- Need: parse and validate JSON `LibrarySpec` (components, functions, actions, prop types/order/optionality, JSON Schema export if used), with error diagnostics (structured fields: source/code/statementId/component/path per fixtures) and compatibility with OpenUI `prompt.md` and fixtures' `library.json`.
- `docs/design.md` open question: "JSON Schema / dynamic prop validation approach in Rust (own types vs schema validator crate); keep public dependency footprint small."

## Candidates (metadata as of 2026-12-24)

| Crate | Latest | MSRV | License | Notes |
| --- | --- | --- | --- | --- |
| `jsonschema` | 0.67.0 (2026-12-20) | 1.85.0 | MIT | Full JSON Schema validator; large transitive tree (`referencing`, `jsonschema-graph/regex/value`, `regex`, `fancy-regex`, `idna`, optional `reqwest`/`tokio` features, etc.). Default features include standard validation; optional async/HTTP resolvers can be disabled. |
| `schemars` | 1.2.3 (2026-10-12) | 1.74 | MIT | Derive/export JSON Schema from Rust types; dependency tree mostly serde/serde_json + optional formats (chrono, uuid, url, etc.); optional `jsonschema` dev-dep only. |
| `serde_path_to_error` | 0.1.20 (2025-09-15) | 1.61 | MIT OR Apache-2.0 | Small (~18 KB crate), tiny deps (serde/serde_json/itoa); wraps serde deserialization to report JSON path of failing field. |
| `serde` / `serde_json` | 1.0.x | low | MIT/Apache-2.0 | Already expected baseline. |
| `thiserror` | 2.0.24 (2026-12-23) | low | MIT/Apache-2.0 | Ergonomic error enums; optional if hand-written `Display`/`Error` preferred. |

(crates.io API versions: jsonschema 0.67.0, schemars 1.2.3, serde_path_to_error 0.1.20, thiserror 2.0.24, serde_json 1.0.157. crates.io license field was null for some queries; version metadata shows licenses: jsonschema MIT, schemars MIT, serde_path_to_error MIT OR Apache-2.0.)

## Evaluation against CrabUI

### Own typed model + serde + hand validation (recommended)

- Define `LibrarySpec`, component/function/action metadata as Rust structs with `#[serde(deny_unknown_fields)]` where spec requires; validate semantic rules (prop order, `$ref`s, `ActionExpression`, reserved names, bindable props) in our own code.
- Pros: zero schema-validator dependency, fastest compile/binary, full control of diagnostics and OpenUI-specific semantics (JSON Schema alone cannot express all prompt/library rules like "root must exist" or positional/order constraints cleanly), easy to align error codes with language fixtures.
- Cons: we write validator logic and maintain it; if we need arbitrary JSON Schema export, derive/emit manually or via schemars.

### Add `serde_path_to_error`

- Keeps parse diagnostics precise ("invalid type at `components.Foo.props`") with a tiny dependency. Worth adopting for parse errors alongside custom semantic diagnostics.

### `schemars` for export only (optional/lazy)

- Good if `LibrarySpec` needs machine-readable JSON Schema export (e.g. for host/tooling); derive schema from our types. But we must ensure schema shape matches OpenUI `library.json`/prompt contract, and `schemars` adds proc-macro/build cost. Defer until a concrete consumer needs JSON Schema export; don't add upfront.

### `jsonschema` runtime validation

- Heavy transitive dependency and feature surface (even with default features, pulls referencing/regex/idna etc.); async/HTTP features must be disabled. Its diagnostics are generic schema paths; we'd still need OpenUI-specific semantic checks and stable error codes. It also duplicates our typed model validation unless we deliberately validate raw JSON against a bundled schema.
- Could be justified only if CrabUI must accept arbitrary third-party LibrarySpec JSON Schema dynamically or validate user-supplied JSON Schema at runtime — not a v0.1 requirement.

## Recommendation

1. **Own typed `LibrarySpec` model + `serde`/`serde_json` + handwritten semantic validation** as the default for v0.1.0.
2. Add **`serde_path_to_error`** for field-path diagnostics (tiny, MSRV compatible) if it meets clippy/MSRV gates.
3. Keep **`schemars`** out unless JSON Schema export becomes a real requirement; if needed later, add it as an optional feature/separate tooling path, not core runtime.
4. Avoid **`jsonschema`** in core unless dynamic schema validation is later required; document decision in ADR/ticket.

## References

- crates.io API: <https://crates.io/api/v1/crates/jsonschema>, `.../schemars`, `.../serde_path_to_error`, `.../thiserror`, `.../serde_json` (queried 2026-12-24).
- docs.rs: <https://docs.rs/jsonschema/latest/jsonschema/>, <https://docs.rs/schemars/latest/schemars/>, <https://docs.rs/serde_path_to_error/latest/serde_path_to_error/>.
- OpenUI `prompt.md` section 2 (LibrarySpec) and `spec/fixtures/1.0/README.md` (test library details).
