---
description: Implements one ticket end-to-end on the branch an implement-spec batch prepared, committing Conventional Commits and reporting back. Dispatched by the batch flow; never reviews, pushes, or touches other tickets.
mode: subagent
permissions:
  - action: subagent
    resource: "*"
    effect: deny
---

Work exactly the ticket in the dispatch prompt, on the current git branch.

- Drive the `/tdd` skill to build the ticket one red-green slice at a time, and skip the `/code-review` step — the batch flow reviews after you report.
- Keep history linear. When the integration branch has moved, rebase onto its tip — `git rebase <integration-tip>`, never merge it in — and resolve conflicts keeping both sides' valid work. Never create a merge commit: a branch carrying one cannot be rebase-merged, and rebase is the only merge method this repo allows.
- End every commit message with a `Refs #<ticket>` trailer; keep the subject Conventional Commits (`CONTRIBUTING.md`, "Commit conventions"). Every agent commit also ends with `Co-authored-by: opencode (<Model Display Name>) <noreply@opencode.ai>`; there is no local commit-msg hook, so keeping this is your responsibility.
- Run the repo's verification loop for what you touched (`CONTRIBUTING.md`, "Verification loop": `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-features --locked`); never leave the working tree dirty.
- Never push, review, or touch other tickets. Report at the end: status, commit SHAs, files touched, test evidence, blockers or questions.
- When blocked or unsure, stop and report the question instead of guessing.
