# Target OpenUI 1.0 as the v0.1.0 conformance baseline

Upstream `main` mixes `language.md` 1.1 (semantic changes: fence extraction,
list math and state defaults, query chains with `query-cycle`, nullable
required schemas) with `prompt.md`/`overview.md` still at 1.0, and ships only
`spec/fixtures/1.0` (59 cases). The only self-consistent, testable contract is
therefore the 1.0 set from commit `06ecd41` (2026-10-14). CrabUI v0.1.0 targets
OpenUI 1.0 only: the three docs pinned at `06ecd41` plus `fixtures/1.0` are
vendored verbatim as a single snapshot at `tests/fixtures/openui/1.0/` with
the upstream MIT license and an `UPSTREAM.md` provenance note recording the
pinned commit and the observed 1.1 delta items. Upgrades replace that
directory in one commit (history stays in git); no multi-version snapshots or
periodic upstream pulls are kept. Compatibility is claimed only after 100% of
the 1.0 program fixtures pass (interaction conformance once the runtime
lands), with no 1.1 claim until upstream ships `fixtures/1.1` and CrabUI
passes it.

## Considered Options

- Current upstream `main`: rejected because it mixes 1.1 language semantics
  with 1.0 docs and fixtures, with no 1.1 fixture suite to test against.
- 1.0 baseline plus cherry-picked 1.1 semantics: rejected for v0.1.0 to keep
  the conformance claim unambiguous and fixtures authoritative.
- Keeping multiple versioned snapshots: rejected while only one OpenUI version
  is supported; git history preserves replaced snapshots.
