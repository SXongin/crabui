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

Agents never merge a PR, except under a **merge grant** the user records in a
spec's `## Landing` section naming the tickets it covers — the user's explicit
go-ahead given in advance (ADR 0011 amendment; `docs/agents/issue-tracker.md`,
"Specs and tickets"). Otherwise they take the work through a green PR (branch,
work, commit, rebase, verify) and stop; the maintainer gives the explicit
go-ahead to merge. No CrabUI spec records a merge grant today: integration mode
is the default, and without a recorded grant every ticket stops at its green PR.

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

Release branches are the one branch-only type: `release/<version>` (for example
`release/0.1.0`), matching the release workflow and the Codex gate's
`release/*` skip. It has no Conventional Commit type.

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
   PRs (ADR 0010). A push to a ready PR is a new head and starts a new review
   round; see *Reviewing* below.
5. **Wait for required checks and review.** Do not merge until the required CI
   checks pass on the PR head and the maintainer gives the go-ahead. Agents
   never merge except under the recorded merge grant described above (ADR 0011
   amendment).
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

## Reviewing

Reviews check two axes separately:

- **Spec**: does the diff implement what the originating issue/spec asked for?
- **Standards**: does it follow `CODING_STANDARDS.md` and the repo conventions?

Flag any place where the diff contradicts an existing ADR explicitly rather than
silently overriding it.

Every non-draft in-repo PR gets a Codex review, except the skips noted below
(`.github/workflows/codex-review.yml`, ADR 0010). It runs on `opened`,
`synchronize`, `reopened`, `ready_for_review` and `edited` — drafts are
skipped until `ready_for_review`, so convert the PR back to draft before a fix
push and flip it ready to request the next round (a push to a ready PR is its
new head and spends one round, cancelling an in-flight older run). It reviews
the diff read-only on the two axes above plus an adversarial
correctness/test-adequacy pass (`.github/codex/prompts/review.md`), and — when
it finds nothing blocking — `github-actions[bot]` approves. The prompt embeds
every issue the PR references — body keywords and `Refs:` commit trailers,
deduplicated and capped — fetched before the model runs; a PR with no
reference, or an unfetchable one, fails the workflow instead of reviewing
without a spec. A head that already has a Codex review comment is skipped on
any later event, so `edited` re-runs only when the prior run failed before
posting a review (for example, a body correction adding a missing reference)
and an unchanged head is never re-reviewed. The approval is deterministic: the
workflow posts the review as a comment, records that comment's ID, and the
approve step reads back exactly that comment and approves only when its final
line is `CODEX_REVIEW_VERDICT: PASS`, pinned to the reviewed commit. A `FAIL`,
a missing marker, or prose after the marker never approves, and it fails the
check, so `gh pr checks`'s green/red mirrors the verdict (red means no
approval; the check is advisory, the approval is what gates). That approval is
what satisfies the `main: review` ruleset's required review for solo work. A
blocking review is a comment with a `FAIL` verdict and no approval, not a
`request-changes`: Actions bots cannot dismiss their own review and would lock
the PR. Fork PRs are skipped (no secrets) and Dependabot PRs are skipped (their
runs get no repository secrets). Release PRs (`release/*`) are skipped too:
their diff is a version bump of code already reviewed on `main`, and the cut
merges with the admin bypass. The admin bypass remains for emergencies; the
bot can never lock the maintainer out. `.github/CODEOWNERS` routes every change
to `@SXongin`.

**Only blocking findings decide the verdict, and blocking is defined.** The
prompt carries the definition (`.github/codex/prompts/review.md`, "What blocks
the merge"): a concrete input, state, or timing the diff newly fails; an unmet
acceptance criterion of a linked issue the PR closes (`Closes`, `Fixes` or
`Resolves`, not `Refs`); a regression the PR introduces; or a silent
contradiction of an accepted ADR. A failure on a changed path whose origin
cannot be established also blocks; flag only issues the PR introduces, and never
turn unchanged code into a blocking finding. Pre-existing defects the diff
neither creates nor makes newly reachable, out-of-scope suggestions, naming and
style, speculative edge cases, "could add a guard", and tests for impossible
inputs are non-blocking: the gate lists them under `Backlog (non-blocking)` and
they never decide the verdict. A change that adds a guard for an input that
cannot occur is itself a non-blocking finding. The gate reports at most 3
blocking and 5 non-blocking findings in full per review, lists any held-back
blocking findings as one-line stubs (`file:line` and one clause), and exempts a
security or data-loss finding the PR introduces or makes newly reachable,
marking it `critical` and blocking. A missing or failed part of the review — an
unreadable diff, or an in-scope claimed criterion (one the diff, the PR
metadata or the appended issues can decide) that the review could not check —
is blocking too.

**A ready head the gate reviews is a new review round.** The approval is pinned
to the reviewed commit and `main: review` requires the last push to be
approved, so a fix, a rebase, or any later commit needs its own PASS. Batch the
blocking findings a round raised — and answer each non-blocking one and carry it
to the PR's deferred list rather than fixing it — re-run the local review at the
same scope, convert the PR back to draft, push once, then flip it ready to spend
one new round. A push made while the PR is ready also runs a round for the new
head (and cancels the in-flight run for the old head). Once the gate passes,
push again only for a real finding (yours or the user's) or a required rebase
(draft, push, ready), and wait for that round's PASS; never merge on a stale
approval. That reviewed head is a new round like any other.

**Gate rounds run autonomously until a stop predicate.** Round 1 is broad
discovery; every later round verifies the remediation and the paths it directly
touches, with the author assembling the fix and the gate re-reading the whole
diff. A round never waits for the user: fix every blocking finding it raised,
answer every non-blocking one into the dossier, re-run the local review at the
same scope, and push once. Continue while the work is converging — that is the
default, not an exception.

Stop and hand the PR over — without waiting — only when one of these predicates
holds:

- **Design-level** — the finding needs a decision the diff cannot make: a
  public contract, an accepted ADR, a schema, or behaviour beyond the linked
  issue's acceptance criteria.
- **Oscillation** — a finding the PR has already fixed reappears, or the same
  failure mode (the same rule, not merely the same category) appears at a new
  site in two consecutive rounds.
- **Non-convergence** — the blocking count has not fallen across two
  consecutive rounds, counting only findings the previous fix did not itself
  introduce; a fix-introduced regression is fixed and does not count as
  evidence for that round.
- **Harm** — fixing the finding would leave the code worse than the defect:
  over-defensive code, a guard for an input that cannot occur, a test for an
  unreachable state, or deleting or replacing a real design. Record the finding
  and why the fix would do more harm than the defect.
- **Backstop** — six gate rounds have been spent. Fix the sixth round's blocking
  findings in one final push; that verification round is the last — a PASS ends
  the loop, a FAIL hands the PR over. A round that fixes a `critical` security
  or data-loss finding does not count toward this number.

A `critical` security or data-loss finding the diff introduces or makes newly
reachable is fixed and pushed in its own round first; it is never deferred and
never waived by a stop predicate. Only non-blocking and out-of-scope findings,
and pre-existing defects the diff neither creates nor makes newly reachable, may
be deferred, into the PR's dossier — a blocking finding is never deferred.
Whenever the loop ends — green or handed over — a non-empty deferred list
becomes a follow-up issue linked from the dossier, a PASS included.

On a stop, write the matched predicate and the remaining findings into the
dossier, leave the PR at its last head, and notify the user; each further gate
round, merging with the admin bypass, or closing the PR is theirs to decide,
never the agent's, and a further round needs a change to the head — an unchanged
head is never re-reviewed. The backstop counts every gate run that posts a
review — a non-draft `opened`, a non-draft `synchronize` push, a `reopened`
run, a `ready_for_review` flip (first or later), or an `edited` run before any
review exists for the head. A draft push triggers no run, and a head with a
review comment is skipped on every later event. A run that fails before the
model (an unfetchable reference, a credential failure) posts none and is not a
round, and the agent never re-runs the gate on an unchanged head to fish for a
different verdict. The local review still runs until no blocking finding
remains.

**The dossier is a PR comment, not the body.** A comment whose first line is
`<!-- gate-dossier -->` records the rounds spent and the deferred findings; it
is updated with `gh api --method PATCH` after each round and before stopping. A
comment does not trigger the gate, so the record never spends a round and cannot
re-review an approved or handed-over head. The body carries
`## Deferred findings` only when the linked issue itself defers an acceptance
criterion, written when the PR opens so the gate can see it.

### Repository operator checklist

The gate's provider settings and the rulesets live in GitHub settings, not in
this repository. The engineering-baseline PR itself is merged by the maintainer
because a PR cannot be reviewed by a workflow added in that same PR; the next PR
exercises the gate end to end. After that merge the operator:

1. Adds the repository secret `GATE_KEY` with a provider API key (the workflow
   falls back to `OPENCODE_API_KEY` when `GATE_KEY` is unset). Optionally sets
   repository variables `GATE_ENDPOINT` and `GATE_MODEL` to move the gate to
   another Responses-compatible provider that accepts a bearer token; left
   unset, the workflow uses the OpenCode Go defaults
   (`https://opencode.ai/zen/go/v1/responses`, `gpt-6-luna`).
2. Enables Actions -> General -> "Allow GitHub Actions to create and approve
   pull requests", so `github-actions[bot]` can post the approval.
3. Sets the five required status checks (`Format`, `Check`, `Test (stable)`,
   `Test (1.85.0)`, `Dependency audit`) on the `main: CI (everyone)` ruleset.
4. Restores the one-approval `main: review` ruleset requirement now that the
   gate exists (rebase-only merges, linear history,
   `require_last_push_approval: true`), keeping the admin bypass for emergencies
   only.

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
gates. `crabui-cli` is implemented and pre-release at `0.0.1`; its unified
`0.1.1` release bump/publish is tracked in
[#74](https://github.com/SXongin/crabui/issues/74), and its deferred
conformance fixture runner in
[#73](https://github.com/SXongin/crabui/issues/73). `crabui-a2ui` remains a
`0.0.1` placeholder. There is no `CHANGELOG.md`, `release-plz`, or `xtask`: a
release PR plus a pushed semver tag (no `v` prefix) is the release process. If a
published version is bad, yank it and cut a patch release rather than mutating
release history.

## Local development

Worktrees live under `.worktrees/<task-name>` (gitignored):

```bash
git worktree add .worktrees/<task-name> -b <type>/<slug> main
```

Remove merged worktrees with `git worktree remove .worktrees/<task-name>`.
