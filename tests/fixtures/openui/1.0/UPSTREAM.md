# OpenUI 1.0 snapshot provenance

This directory is a verbatim copy of the pinned OpenUI 1.0 contract used by
CrabUI v0.1.0. See `docs/adr/0001-openui-1-0-spec-baseline.md` and
`docs/adr/0002-implementation-sourcing-and-attribution.md`.

- Origin: <https://github.com/thesysdev/openui>
- Pinned commit: `06ecd41cec7da67774b3abfbbd662b3059a494ef` (`06ecd41`)
- Commit date: 2026-10-14 (`spec: OpenUI 1.0 specification (#1277)`)
- License: MIT, Copyright (c) 2011-2024 Thesys Inc. The upstream `LICENSE` is
  copied verbatim in this directory.
- Vendored files:
  - `spec/language.md`, `spec/prompt.md`, and `spec/overview.md` at `06ecd41`,
    placed at this directory root as `language.md`, `prompt.md`, and
    `overview.md`.
  - `spec/fixtures/1.0/` at `06ecd41` (`README.md`, `library.json`, the eight
    area directories, and all 59 case directories) placed verbatim at this
    directory root.

This snapshot is read-only input: no test, build script, or formatter writes
to files here. Upgrading the contract replaces this directory in one commit;
git history preserves the previous snapshot.

## Observed upstream 1.1 delta

As recorded in ADR 0001, upstream `main` mixes OpenUI 1.1 semantics into
`language.md` while `prompt.md` and `overview.md` remain at 1.0 and only
`spec/fixtures/1.0` (59 cases) is shipped. Observed 1.1 delta items relative
to pinned `06ecd41`:

- Fence extraction changes (inline code vs. fences, code on the opening fence
  line, `openui-js` script blocks skipped, block/prose selection rules).
- List math for `@Round`, `@Abs`, `@Floor`, and `@Ceil`.
- Parse-time evaluation of expression state defaults.
- Query dependency scheduling and the `query-cycle` error code.
- Nullable required schemas.

CrabUI v0.1.0 targets only this pinned 1.0 snapshot and makes no 1.1 claim;
`06ecd41` is the last self-consistent 1.0 set of the three documents plus the
1.0 fixtures.
