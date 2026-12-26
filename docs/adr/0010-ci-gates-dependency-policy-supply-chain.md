# CI gates, dependency policy, and supply-chain tooling

> **Amendment (2026-12-26) — action pin version comments:** All actions are
> pinned to full commit SHAs with a version comment. `dtolnay/rust-toolchain`
> publishes only the moving `v1` tag (no `vX.Y.Z` release tags), so its
> full-SHA pins carry `# v1`; all other actions carry their `# vX.Y.Z` tag.

CrabUI v0.1.0 uses a lean, cola-shaped GitHub Actions CI workflow, a
permissive dependency policy enforced by `cargo-deny`, weekly advisory/OSV and
OpenSSF Scorecard workflows, grouped Dependabot updates, and cola-mirrored
rulesets on `main` with linear history and one required approval supplied by
the cola-style Codex review gate.

## CI workflow

One `.github/workflows/ci.yml`, triggered on `pull_request` and `push` to
`main`, with `concurrency` cancel-in-progress, top-level
`permissions: contents: read`, `--locked` on every cargo invocation, a job
timeout, and Linux (`ubuntu-latest`) only. Actions are pinned to full commit
SHAs with a `# vX.Y.Z` comment (following cola's pins), using
`actions/checkout`, `dtolnay/rust-toolchain`, `Swatinem/rust-cache`, and
`EmbarkStudios/cargo-deny-action`. Toolchains are explicit (`stable` and
`1.85.0`); there is no `rust-toolchain.toml`, so local developers keep their
own toolchain while `rust-version = "1.85"` stays the contract.

Required checks:

- `Format`: `cargo fmt --all --check`
- `Check`: `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `Test (stable)`: `cargo test --workspace --all-features --locked`
- `Test (1.85.0)`: `cargo test --workspace --locked` on Rust 1.85.0
- `Dependency audit`: `cargo deny check` (all checks) on every PR and push

No feature powerset (`cargo-hack`) matrix: stable `--all-features` is
equivalent while crates expose no optional features; add one only if real
features appear. Deliberately not ported from cola for v0.1.0: classify /
docs-only / draft gating, release-branch special-casing, coverage/Codecov,
macOS/Windows test legs, and docs-drift xtask checks. Scheduled fuzzing is
deferred until fuzz targets exist; `cargo fuzz` stays manual. Release and
publish mechanics belong to the release/versioning ticket.

## MSRV

`rust-version = "1.85"` stays: 1.85 is the first toolchain supporting edition
2024, giving Rust library consumers the widest compatible toolchain range, and
Cargo resolver v3 keeps dependency resolution MSRV-aware. The MSRV promise is
enforced by the full `Test (1.85.0)` job, not just metadata. Raising the floor
would only buy newer std/crate APIs the crate does not currently need.

## Dependency policy

Dependencies stay minimal: expected runtime dependencies are `serde`,
`serde_json` (`preserve_order`/`indexmap`), `serde_path_to_error`, a pinned
Unicode collation crate, and a safe regex engine (ADR 0005); `proptest` is the
main dev-dependency (ADR 0009). ADR 0007 keeps `thiserror`/`anyhow`/`eyre` out,
and no async runtime, HTTP, UI, or LLM crates may enter `crabui`.

`deny.toml` enforces:

- advisories: deny vulnerabilities (yanked `warn`, unmaintained `workspace`,
  matching cola);
- licenses: allow `MIT`, `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`,
  `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Unicode-3.0`, `Zlib`;
- sources: deny unknown registries and git sources (crates.io only);
- bans: deny wildcard version requirements; multiple versions `warn`;
- no hard crate-name ban list: cargo-deny cannot scope bans per crate, so the
  async/HTTP/UI/error-crate prohibitions are enforced by ADR review.

Adding a dependency requires review confirming necessity, MSRV compatibility,
license/source compliance, and the dependency-policy boundaries.

## Supply-chain tooling

- `cargo-deny` is the single audit/license/source gate in required CI; no
  `cargo-audit` in CI.
- Dependabot runs weekly for `cargo` (patch/minor group) and `github-actions`
  (one group for all actions, keeping SHA pins and version comments in sync),
  with no auto-merge, matching cola.
- `audit.yml` (weekly cron + `workflow_dispatch`) mirrors cola: pinned
  `EmbarkStudios/cargo-deny-action` advisory check plus an OSV lockfile scan
  for optional/uncompiled dependencies (version and SHA-256 pinned); off the
  PR path so third-party outages never fail a required check.
- `scorecard.yml` mirrors cola's OpenSSF Scorecard workflow (schedule, push to
  `main`, `branch_protection_rule`, `workflow_dispatch`) uploading SARIF.

## Branch protection and review gate

`main` mirrors cola's rulesets:

- `all: linear history (admin bypass)`: required linear history.
- `main: CI (everyone)`: strict required status checks (`Format`, `Check`,
  `Test (stable)`, `Test (1.85.0)`, `Dependency audit`; up to date before
  merge), required linear history, non-fast-forward deny, deletion deny.
- `main: review (admin bypass)`: allowed merge methods `["rebase"]` only (no
  squash, no merge commits), 1 required approving review,
  `require_last_push_approval: true`, `dismiss_stale_reviews_on_push: false`,
  `require_code_owner_review: false` (sole maintainer). `.github/CODEOWNERS`
  routes to `* @SXongin` like cola.

The one required approval is supplied by porting cola's full Codex review
workflow mechanics: skip drafts/forks/Dependabot/release PRs, one review per
head, pinned `openai/codex-action` on `ubuntu-24.04`, credential preflight,
linked-issue prompt collection, and comment-ID-anchored approval only when the
review comment's exact standalone line is `CODEX_REVIEW_VERDICT: PASS`. The
review prompt is adapted to CrabUI's `AGENTS.md`, `docs/design.md`,
`docs/adr/`, and linked ticket specs, and updated when contribution docs land.
Repository prerequisites mirror cola: Actions setting "Allow GitHub Actions
to create and approve pull requests" enabled, and `GATE_KEY` secret (plus
optional `GATE_ENDPOINT`/`GATE_MODEL` variables) configured.

## Considered Options

- Full cola CI parity now: rejected as unnecessary ceremony for a new
  pure-Rust workspace; classify/draft gating, coverage, platform legs, and
  docs-drift checks are deferred.
- Coverage and nextest gates: rejected for v0.1.0 (ADR 0009).
- Hard crate-name bans in `deny.toml`: rejected because workspace-wide bans
  are blunt and can block legitimate dev-dependencies; review policy covers
  the architectural prohibitions.
- `cargo-audit` in CI: rejected; cargo-deny advisories plus weekly OSV scan
  cover advisories without duplicate work.
- Squash or merge-commit merges: rejected; linear history with rebase-only
  merges is the policy.
- Raising MSRV above 1.85: rejected for v0.1.0; it narrows consumer
  compatibility without a present need.
- `rust-toolchain.toml` pinned to 1.85: rejected; CI selects explicit
  stable/1.85.0 toolchains while local developers keep their own.
- Scheduled fuzz workflow now: deferred until fuzz targets exist.
