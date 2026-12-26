# Release, versioning, compatibility, docs, and contribution workflow

> **Amendment (2026-12-26) — merge grant exception:** Agents never merge,
> except under a **merge grant** the user records in a spec's `## Landing`
> section naming the tickets it covers — the user's explicit go-ahead given in
> advance. No CrabUI spec records a merge grant today: integration mode is the
> default, and without a recorded grant every ticket stops at its green PR.
> This amends the "agents never merge" rule below; `CONTRIBUTING.md` and
> `docs/agents/issue-tracker.md` ("Specs and tickets") state the same rule.

CrabUI v0.1.0 follows standard pre-1.0 semantic versioning, publishes only the
two implemented crates from a tag-triggered Trusted Publishing workflow, ships
lean library documentation with enforced `missing_docs`, and adopts a standard
open-source contribution baseline without local git hooks.

## Versioning and compatibility

- Public API compatibility follows pre-1.0 semver: `0.1.x` patch releases do
  not break the public API, observable behavior, or the MSRV; breaking API or
  behavior changes bump the minor version (`0.2.0`); raising `rust-version =
  "1.85"` requires at least a minor bump. Crate names stay locked as decided
  in `AGENTS.md`.
- An OpenUI spec baseline upgrade is treated as a breaking change and needs at
  least a minor bump unless the upgrade is proven behavior-neutral.
- The policy is stated in the root `README.md` and `CONTRIBUTING.md`.
- v0.1.0 publishes only the in-scope crates: `crabui` and
  `crabui-channel-feishu` at `0.1.0`. `crabui-a2ui` and `crabui-cli` remain
  `0.0.1` placeholders on crates.io and in the workspace by using an explicit
  `version = "0.0.1"` instead of inheriting `workspace.package.version`; they
  are not republished until their own milestone (P3).

## v0.1.0 definition of done

The real `0.1.0` release is cut only when:

- P0–P2 core + Feishu are implemented per `docs/design.md`, `docs/feishu.md`,
  and the ADRs;
- all OpenUI 1.0 program and interaction conformance fixtures pass with an
  empty xfail manifest;
- prompt goldens, Feishu goldens/validator tests, and property tests pass;
- the required workspace CI gates pass on stable and Rust 1.85.0;
- README and crate READMEs no longer describe `0.0.1` placeholders and the
  docs surface below is in place;
- ADRs and `GLOSSARY.md` reflect the final decisions;
- the `0.1.0` tag is pushed and both crates are published to crates.io.

Manual `cargo fuzz` smoke runs remain an ongoing manual activity per ADR 0009
and are not a release blocker. `crabui-a2ui`, `crabui-cli`, and P3 are out of
scope.

## Release process

1. Open a release PR on `main` that bumps `workspace.package.version` to
   `0.1.0` for `crabui` and `crabui-channel-feishu` (placeholders stay
   explicitly `0.0.1`), updates README/docs status, and passes all required
   gates and the Codex review gate.
2. After the release PR is merged, the maintainer creates an annotated tag
   `0.1.0` (plain semver, no `v` prefix, matching cola's convention) on the
   merge commit and pushes it.
3. `.github/workflows/release.yml` triggers on pushed semver tags and:
   - validates the tag is valid semver and equals the version of both
     published crates;
   - runs the workspace test gate and
     `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
     before publishing anything;
   - authenticates to crates.io with Trusted Publishing through
     `rust-lang/crates-io-auth-action` (`id-token: write`, no long-lived
     crates.io token; the trusted publisher is configured for this repository
     and workflow filename);
   - publishes `crabui` first, waits/retries for crates.io index propagation,
     then publishes `crabui-channel-feishu` with `--locked`;
   - creates the GitHub Release with auto-generated notes.
4. There is no protected GitHub `environment` gate for v0.1.0 and no
   `CHANGELOG.md`, `release-plz`, `xtask`, or release-notes generation job.
   Pushing the tag is the deliberate release action. If publishing fails after
   `crabui` succeeded, rerun the workflow for the tag; if a published version
   is bad, yank it and cut a patch release rather than mutating release
   history.

## Documentation

- Rewrite the root `README.md` for `0.1.0` with real status, the crate table,
  a quick example, compatibility summary, and links. Refresh each crate
  `README.md` with a real one-paragraph purpose and pointers to docs.rs and
  the repo docs.
- Add crate-level rustdoc to the published crates with runnable doc examples
  where valuable. Enable `missing_docs = "deny"` through `[workspace.lints]`
  on the published crates so the existing required `Check` clippy job enforces
  documented public items.
- Add `[package.metadata.docs.rs] all-features = true` to the published
  crates; add `docsrs` cfg metadata only if a docs.rs-only cfg is introduced.
- Rule for docs placement: `docs/design.md`, `docs/feishu.md`, ADRs, and
  `GLOSSARY.md` remain repository docs; no mdbook or GitHub Pages site is
  added for v0.1.0.
- The rustdoc `-D warnings` build runs in the release workflow and on the
  release PR checklist, not as a new required CI job (ADR 0010 stays at five
  required checks).

## Contribution and governance

Add the OSS baseline files:

- `CONTRIBUTING.md`, adopted from cola but trimmed to CrabUI:
  - trunk-based development on `main`; short-lived `<type>/<slug>` branches;
    rebase onto `main`; rebase-only merges (no squash, no merge commits);
    delete branches after merge;
  - Conventional Commits (`<type>(<scope>)?: <subject>`, allowed types
    `feat`, `fix`, `docs`, `style`, `refactor`, `test`, `chore`, `ci`,
    `build`, `perf`, `revert`, subject ≤ 72 characters);
  - every PR references an issue (`Closes #N` or `Refs #N`); create an issue
    first if none exists, because the Codex review gate collects linked issue
    references;
  - verification loop: `cargo fmt --all --check`,
    `cargo clippy --workspace --all-targets --locked -- -D warnings`,
    `cargo test --workspace --all-features --locked`, plus the `#verify`
    sub-agent when a real-binary recipe applies;
  - agents follow `AGENTS.md`, never merge, and add
    `Co-authored-by: opencode (<Model Display Name>) <noreply@opencode.ai>` to
    commits; the maintainer gives the merge go-ahead;
  - ADR/GLOSSARY update rules, NOTICE/attribution checks (ADR 0002), the
    GitHub issue tracker/triage labels/wayfinder conventions in
    `docs/agents/`;
- `.github/pull_request_template.md` with What / Why / How tested plus a
  checklist for tests, ADR/GLOSSARY updates, and NOTICE/attribution review;
- `SECURITY.md` directing reports to GitHub private vulnerability reporting
  at `https://github.com/SXongin/crabui/security/advisories/new` with no email
  address;
- `CODE_OF_CONDUCT.md`: Contributor Covenant 2.1 with enforcement contact
  `SXongin@outlook.com`;
- minimal YAML issue forms: bug report (`needs-triage`, `bug`) and feature
  request (`needs-triage`, `enhancement`), with no cola-specific installation
  or Feishu fields.

No local git hooks, lefthook, commit-message CI linter, `SUPPORT.md`, or
additional issue-template config is added for v0.1.0; CI, the PR template,
and the Codex review gate enforce the workflow.

## Considered Options

- Freezing the `0.1.0` public API as a near-stable promise: rejected; the
  engine is still pre-1.0 and explicit pre-1.0 semver keeps room to refine the
  API.
- Tying crate versions to the OpenUI spec version: rejected; crate API
  versioning is independent of the contract baseline.
- Publishing all four crates at `0.1.0`: rejected; placeholders should not
  claim a release version matching real core/Feishu content. Keeping the
  workspace uniformly at `0.1.0` while leaving placeholders unpublished was
  also rejected to avoid a misleading version in git.
- cola-style `cargo xtask release`, `release-plz`, or a `CHANGELOG.md` file:
  rejected for v0.1.0; a release PR + tag-triggered workflow is the smallest
  reproducible, token-free mechanism. Release note automation is additive
  later if needed.
- A protected `release` environment approval: rejected for v0.1.0; single
  maintainer and pushing the tag is already deliberate.
- An mdbook/GitHub Pages site or required `Docs` CI job: rejected; keep docs
  in-repo/docs.rs and ADR 0010's lean five-check CI, with rustdoc gating the
  release workflow.
- Warn-only `missing_docs`: rejected; published public API should be
  documented, and the existing clippy `-D warnings` gate enforces it for free.
- Full cola governance parity (lefthook, commit-msg lint, `SUPPORT.md`,
  richer issue templates): rejected as unnecessary tooling for v0.1.0.
