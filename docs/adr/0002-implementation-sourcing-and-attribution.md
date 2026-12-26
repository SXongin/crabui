# Implementation sourcing and attribution policy

CrabUI is spec- and fixture-driven: the default is independent Rust
implementation from the pinned OpenUI 1.0 contract, vendored fixtures, and
`docs/feishu.md`. Where those are silent (for example exact Feishu prop
schemas or callback edge cases), narrow, documented ports are allowed rather
than wholesale copying. The `SXongin/openui` branch `feat/channels-feishu` is
first-party work of the maintainer and may be re-implemented or translated
freely without separate attribution; only official Thesys/OpenUI and other
third-party sources require it. Attribution applies to copied or closely
translated expression (code, prompt text, schemas, tests, fixtures), not to
independently derived behavior, and is recorded through a concise `NOTICE`,
short origin-and-commit header comments on affected files, and the upstream
`LICENSE` plus `UPSTREAM.md` inside the vendored spec snapshot. Reviewers check
these via a checklist item in the ADR/AGENTS.md rule rather than a custom CI
guard for v0.1.0.
