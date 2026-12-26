# Contributing to CrabUI

Welcome! This file is the contract for how changes land in this repo. Humans
and agents alike are expected to follow it.

## Code of conduct

Participation in this project — issues, pull requests, discussions — is covered
by the [Contributor Covenant](CODE_OF_CONDUCT.md). Report unacceptable behavior
to the address in that file.

## Before you start

- Read `AGENTS.md` before changing anything; it lists the locked decisions for
  the workspace.
- Read `docs/design.md` for architecture and boundaries, `docs/feishu.md` for
  the Feishu channel contract, and `README.md` for published crate status.
- Read `GLOSSARY.md` and `docs/adr/` before designing anything: use the
  glossary's vocabulary and don't silently contradict an existing ADR (surface
  it instead).
- Keep PRs small and focused on one thing. A reviewable diff is more valuable
  than a big one.

## Branch workflow

This is a **trunk-based (TBD)** repo with **rebase-linear** history. `main` is
the only long-lived branch. Every piece of work rides a short-lived branch
pulled off `main` and lands back on `main` via PR.

1. **Start on `main`**: `git switch main && git pull`.
2. **Branch off `main`** with a short-lived `<type>/<slug>` name.
3. **Do the work** on that branch, in small Conventional Commits.
4. **Rebase onto `main`** before merging:
   `git switch main && git pull`, then `git switch <branch> && git rebase main`.
   Merge commits are not used; history stays linear.
5. **Open a PR** with base `main` and pass the verification loop. `main`
   accepts **rebase-only** merges: no squash, no merge commits.
6. **Delete the branch after merge** and start the next task from a fresh
   branch off updated `main`.

Agents never merge a PR. They take the work through a green PR (branch, work,
commit, rebase, verify) and stop; the maintainer gives the explicit go-ahead to
merge.

### Branch naming

Use `<type>/<slug>`, where `type` matches the change's Conventional Commit type
(`feat/`, `fix/`, `docs/`, `style/`, `refactor/`, `test/`, `chore/`, `ci/`,
`build/`, `perf/`, `revert/`) and `slug` is short, kebab-case, and names what
the branch changes:

```text
feat/parser-streaming
fix/feishu-form-decode
docs/contributing-baseline
```

## Commit conventions

Commits follow [Conventional Commits](https://www.conventionalcommits.org/):
`<type>(<scope>)?: <subject>`.

- Allowed types: `feat`, `fix`, `docs`, `style`, `refactor`, `test`, `chore`,
  `ci`, `build`, `perf`, `revert`.
- `scope` is optional and lowercase, e.g. `fix(feishu): ...`.
- Subject line is at most 72 characters.

Examples:

```text
feat(parser): add streaming statement scanner
fix(feishu): reject nested form elements
docs(adr): record CI gate policy
```

### Agent attribution

Commits created by an agent end with one `Co-authored-by:` trailer naming the
agent and the model that produced the commit:

```text
Co-authored-by: opencode (<Model Display Name>) <noreply@opencode.ai>
```

For example, `Co-authored-by: opencode (DeepSeek V4.1 Flash) <noreply@opencode.ai>`.
Resolve the model name from the session; never hardcode it.

## Verification loop

Run these checks on the tree that ships, before pushing:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-features --locked
```

CI also runs `cargo test --workspace --locked` on the Rust 1.85.0 MSRV and
`cargo deny check` for dependency licenses, sources, and advisories (ADR 0010).
There is no `rust-toolchain.toml`; local developers keep their own toolchain,
while `rust-version = "1.85"` stays the contract.

When a change touches real-binary behavior and a recipe matches in
`.agents/skills/verify-crabui/`, dispatch the `verifier` sub-agent with the
`#verify` flow. The orchestrating session does not drive the recipe directly.

## Pull request rules

1. **Title** is a Conventional Commits subject; it lands on `main` verbatim
   through the rebase merge.
2. **Description** follows `.github/pull_request_template.md`: What, Why, and
   How tested.
3. **Reference an issue — always.** The Codex review gate collects linked issue
   references from the PR body and `Refs: #N` commit trailers, and fails before
   review when neither carries one. If no issue exists yet, **create one first**
   (`docs/agents/issue-tracker.md`). Use `Closes #N` for an issue the PR
   completes and `Refs #N` for one it relates to; give every auto-closed issue
   its own keyword.
4. **Open it as a draft, and mark it ready when the code is final.** The Codex
   review gate skips draft PRs, along with forks, Dependabot PRs, and release
   PRs (ADR 0010).
5. **Wait for required checks and review.** Do not merge until the required CI
   checks pass on the PR head and the maintainer gives the go-ahead. Agents
   never merge.
6. **Record decisions and vocabulary.** Hard-to-reverse architectural decisions
   are ADRs in `docs/adr/`; accepted ADR bodies are append-only (additions and
   amendment banners only, never rewrite existing text). Use `GLOSSARY.md`
   terms rather than synonyms it avoids.
7. **Attribution check.** If the change copies or closely translates
   third-party expression, follow ADR 0002: a `NOTICE` entry, a short
   origin-and-commit header on the affected file, and the upstream `LICENSE` +
   `UPSTREAM.md` for vendored snapshots. Translations from the first-party
   `SXongin/openui` branch `feat/channels-feishu` do not need fork attribution.
   Reviewers confirm this on the PR checklist; there is no custom CI guard for
   v0.1.0.

## Issue tracker and agent docs

GitHub issues and specs are tracked in `SXongin/crabui` with the `gh` CLI; see
`docs/agents/issue-tracker.md`, `docs/agents/triage-labels.md`, and
`docs/agents/domain.md`. Agents follow `AGENTS.md`, including the issue-tracker
and triage-label conventions.

## Versioning and releases

CrabUI follows standard pre-1.0 semantic versioning (ADR 0011): `0.1.x` patch
releases do not break the public API, observable behavior, or the MSRV; breaking
API or behavior changes bump the minor version; raising
`rust-version = "1.85"` requires at least a minor bump. An OpenUI spec baseline
upgrade is breaking unless proven behavior-neutral. Crate names stay locked.

v0.1.0 publishes only `crabui` and `crabui-channel-feishu` from a tag-triggered
Trusted Publishing workflow after a release PR bumps the version and passes the
gates. `crabui-a2ui` and `crabui-cli` remain `0.0.1` placeholders. There is no
`CHANGELOG.md`, `release-plz`, or `xtask`: a release PR plus a pushed semver tag
(no `v` prefix) is the release process. If a published version is bad, yank it
and cut a patch release rather than mutating release history.

## Local development

Worktrees live under `.worktrees/<task-name>` (gitignored):

```bash
git worktree add .worktrees/<task-name> -b <type>/<slug> main
```

Remove merged worktrees with `git worktree remove .worktrees/<task-name>`.
