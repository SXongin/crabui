# LibrarySpec validation: own typed model with raw schema passthrough

CrabUI owns a lossless `LibrarySpec` model (`serde`) that keeps the OpenUI
`schema` section as raw ordered JSON and derives a validated view (prop order,
required/optional props, types, action refs, binding markers) when validated.
Property key order is positional in OpenUI, so `serde_json`'s `preserve_order`
feature (via `indexmap`) is enabled; `serde_path_to_error` supplies JSON-path
diagnostics. Validation enforces all OpenUI 1.0 `prompt.md` §3.1 rules plus
structural consistency between `schema` and the derived `components` /
`functions` / `actions` entries; unknown fields on spec/entry objects are
denied, while raw JSON Schema subtrees pass through untouched. The schema wins
over stored signatures (canonical signatures are rebuilt from it, extracting
`$binding<...>` markers from the stored signatures). Invalid specs produce a
collect-all `SpecErrors` wrapper around `SpecError { code, path, message }`
with JSON Pointer paths, independent of the global diagnostics model for now.
`jsonschema` and `schemars` are rejected for v0.1.0: the stored schema already
is the JSON Schema document and is exposed losslessly; no schema generation is
needed and `jsonschema`'s dependency weight and generic diagnostics do not fit
the headless core. `Library.extend` mutation semantics (§2.8) are deferred;
v0.1.0 validates finished LibrarySpec documents only.

## Considered Options

- `jsonschema` runtime validation: rejected for the heavy transitive dependency
  tree and generic diagnostics; OpenUI-specific semantic rules still need
  hand-written checks.
- `schemars` export: deferred until a concrete consumer needs generated JSON
  Schema; the spec already carries its schema.
- Fully typed JSON Schema model: rejected because it would have to model
  arbitrary JSON Schema keywords and would not preserve unknown schema
  extensions.
