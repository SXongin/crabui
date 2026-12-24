# Research: Rust CI, quality gate, and supply-chain tooling

Date: 2026-12-24
Ticket: Research: Rust CI, quality gate, and supply-chain tooling
Sources: GitHub Releases API (official repos), crates.io API, official docs (crates.io trusted publishing, Cargo Book).

## CrabUI baseline needs

- Workspace: 4 crates (`crabui`, `crabui-channel-feishu`, `crabui-a2ui`, `crabui-cli` placeholders); Rust edition 2024, `rust-version = 1.85`.
- Existing quality gates (`AGENTS.md` / `docs/design.md`):
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- Constraints: minimal dependencies, no unsafe, no async runtime. Engineering baseline should be simple and enforceable.

## Current tooling landscape (versions verified 2026-12-24)

### GitHub Actions

- `actions/checkout` latest release **v7.0.1** (repo `actions/checkout`).
- `actions/cache` latest **v6.1.0** (`actions/cache`).
- `dtolnay/rust-toolchain` tag **v1** (widely used pinned toolchain setup; supports explicit `1.85` / stable).
- `taiki-e/install-action` latest **v2.91.7** (convenient prebuilt cargo binaries, e.g. nextest/deny/audit).
- Common Rust CI shape: matrix over stable + MSRV (`1.85.0`), `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; cache `~/.cargo` and `target` with a key on `Cargo.lock`.

### Test runner / coverage / MSRV

- `cargo-nextest` latest **0.9.154** (crates.io). Faster parallel runner with per-test isolation/retries/CI profile; optional for v0.1 but useful for larger fixture suites. Standard `cargo test` remains required for contributor parity.
- MSRV check: run `cargo check --workspace --all-targets` (or test) on Rust `1.85.0` using `dtolnay/rust-toolchain@1.85.0`; optional `cargo-hack` for feature powerset if features appear.
- Coverage: `cargo-llvm-cov` / tarpaulin are useful but can be a non-blocking report; no coverage requirement exists in `docs/design.md`. Keep optional/deferred to avoid flaky gates.

### Supply chain / dependencies

- `cargo-deny` latest **0.22.3** (crates.io; repo `EmbarkStudios/cargo-deny` release 0.22.3): checks advisories, bans, licenses, sources in one config (`deny.toml`). Good fit for MIT/Apache-only dependency policy and duplicate-crate control.
- `cargo-audit` latest **0.23.0** (crates.io; RustSec): advisory DB scan (`RUSTSEC`). `cargo-deny` advisories overlap; choose one primary (deny) rather than both in CI unless audit is desired for local use.
- Dependency updates: GitHub **Dependabot** (native `cargo` ecosystem + `github-actions` ecosystem, grouping) or **Renovate**. Dependabot requires no third-party app/secret and is simplest for a small repo; can group minor/patch updates and auto-merge only if branch protection/tests allow.
- Avoid unnecessary runtime deps; verify with `cargo tree --duplicates` or deny `multiple-versions = "warn"`.

### Release / publish

- Cargo workspace publishing: `cargo publish --workspace` or ordered per-crate; publish leaves first (`crabui` before dependents: `crabui-channel-feishu`, `crabui-a2ui`, `crabui-cli`).
- `cargo-release` latest **1.1.7** (crates.io; binary crate `cargo-bins/cargo-release` released 1.1.7): local/CI version bump, tag, publish helper.
- `release-plz` latest **0.5.0** (crates.io; repo `release-plz/release-plz` release `release-plz-v0.5.0`): PR-based changelog/versioning/publishing automation for workspaces; more automation/stronger opinions.
- **crates.io Trusted Publishing** (official docs <https://crates.io/docs/trusted-publishing>; RFC 3691; announced 2025-07, GitLab beta noted): use `rust-lang/crates-io-auth-action@v1` with `id-token: write` to exchange GitHub OIDC for a ~30-minute token; no stored long-lived token. **Caveat**: trusted publisher config can only be set after a crate already exists — existing `0.0.1` placeholders already satisfy this, but the first publish under a new crate name would need a token. Can enforce "trusted publishing only" in crate settings. Recommended for future releases; pin actions by commit SHA or reviewed major tag.
- `cargo publish --dry-run`/`cargo package` in CI is a low-cost release sanity check.
- Changelog: `git-cliff`/`cargo-changelog` or hand-written `CHANGELOG.md`; release-plz can generate one. For small repo, hand-written or release-plz.
- docs.rs: automatic on crates.io publish; only needs crate metadata/docs build config (`docs.rs` metadata in `Cargo.toml` if custom features/all-features), no workflow required.

### Branch protection / CI expectations

- Required checks: fmt, clippy, test (stable), MSRV `1.85` check/test; optional `cargo deny check`.
- Use `concurrency` to cancel superseded PR runs; minimal `permissions: contents: read`; `pull_request` + `push` to `main`.
- Avoid over-engineering: coverage upload, benchmarks, nightly-only lints, and automatic release PRs can be added after v0.1.0 code exists.

## Recommendation (minimal v0.1.0 baseline)

1. `.github/workflows/ci.yml`:
   - `fmt` job: `cargo fmt --all --check`
   - `clippy` job/stable: `cargo clippy --workspace --all-targets -- -D warnings`
   - `test` matrix: stable and `1.85.0` MSRV → `cargo test --workspace` (optionally nextest later)
   - `deny` job: `cargo deny check` with `deny.toml` (advisories, licenses allow MIT/Apache-2.0/BSD/ISC etc., bans duplicates as warn, unknown registries deny)
2. Dependabot config for `cargo` and `github-actions` (weekly, grouped).
3. Release: manual `cargo publish`/`cargo release` for `0.1.0` handoff or simple tag-triggered workflow using Trusted Publishing (`rust-lang/crates-io-auth-action@v1`) and `cargo publish --workspace`; no release-plz until cadence justifies it. Add `CHANGELOG.md` and docs.rs metadata.
4. Defer nextest, coverage, release-plz, nightly/fuzz CI until post-v0.1 or until tests are large enough to need them.

## References

- <https://github.com/actions/checkout/releases/latest> (v7.0.1)
- <https://github.com/actions/cache/releases/latest> (v6.1.0)
- <https://github.com/dtolnay/rust-toolchain> (v1 tag)
- <https://github.com/taiki-e/install-action/releases/latest> (v2.91.7)
- <https://crates.io/crates/cargo-nextest> (0.9.154), <https://cargo-nextest.nextest.dev/>
- <https://crates.io/crates/cargo-deny> (0.22.3), <https://embarkstudios.github.io/cargo-deny/>
- <https://crates.io/crates/cargo-audit> (0.23.0), <https://rustsec.org/>
- <https://crates.io/crates/cargo-release> (1.1.7), <https://crates.io/crates/release-plz> (0.5.0)
- <https://crates.io/docs/trusted-publishing>, <https://github.com/rust-lang/crates-io-auth-action>
- Cargo Book: <https://doc.rust-lang.org/cargo/reference/publishing.html>, workspace publishing docs.
