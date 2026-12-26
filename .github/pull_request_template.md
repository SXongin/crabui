## What
<!-- One paragraph: what does this change do? -->

## Why
<!-- The problem it solves. Reference an issue — ALWAYS: the Codex review gate
     collects references from this body and from `Refs: #N` commit trailers, and
     fails before the model runs when neither carries one. Create an issue first
     if none exists (CONTRIBUTING.md "Pull request rules"). Use `Closes #N` for
     an issue this PR completes and `Refs #N` for one it relates to. Leave the
     examples as `#N`: a literal number here is collected as this PR's own
     reference. -->

## How tested
<!-- Commands run from CONTRIBUTING.md's "Verification loop", plus specific
     `cargo test` filters for what changed. -->

## Checklist

- [ ] Tests cover the change (or the PR explains why not) and the verification loop passes locally.
- [ ] Release PRs: `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` passes (ADR 0011).
- [ ] ADRs / `GLOSSARY.md` updated if a decision or domain vocabulary changed.
- [ ] `NOTICE` and/or file attribution updated for any copied or closely translated third-party expression (ADR 0002).
