# Research: OpenUI spec and conformance fixture baseline

Date: 2026-12-24
Ticket: Research: OpenUI spec and fixtures baseline (1.0 vs newer)
Primary source: <https://github.com/thesysdev/openui> (MIT, default branch `main`)

## Current state of the specification

- The upstream repository is `thesysdev/openui` (MIT). Its `spec/` directory contains exactly `language.md`, `prompt.md`, `overview.md`, and `fixtures/` (`gh api repos/thesysdev/openui/contents/spec`).
- Latest `main` activity on the spec:
  - `06ecd41` (2026-10-14): `spec: OpenUI 1.0 specification (#1277)` — introduced the 1.0 docs and fixture layout.
  - `eaac246` (2026-11-04): `OpenUI 1.1 (#1480)` — updated `language.md`.
  - `4c1d477` (2026-12-22): `lang-core: describe the library fully in the system prompt (#2002)` — latest change touching `language.md`.
- The version headers are currently **mixed**: `language.md` says **1.1**, while `prompt.md` and `overview.md` still say **1.0**. There is no `fixtures/1.1/`; only `spec/fixtures/1.0/` exists.
- The docs are living documents on `main` rather than frozen release tags: releases are npm package releases (`@openuidev/lang-core@1.4.2`, etc.) whose versions do not map 1:1 to "spec 1.0/1.1".
- The language spec's changelog (`language.md`, Appendix C) records **2026-10-12: 1.0**, released with `@openuidev/lang-core` and `@openuidev/react-lang` 1.0.0. It describes the 1.0 additions: conformance fixtures, message protocol, backward-compatible stored UIs, custom functions/actions, single-action wrapper, any-value `@ToAssistant` context, form state at action time, `unknown-function` error, streaming equals batch parse, and statement-boundary merging.

## Conformance fixtures

- Location: `spec/fixtures/1.0/`; `README.md` documents runner requirements and comparison rules.
- Layout: `library.json` (one shared `LibrarySpec`) plus `<area>/<NNN-short-name>/` directories, each with `input.oui` (or `chunks.json`), `expected.json`, optional `patch.oui`, `interactions.json`, and `validation.json`.
- Areas and case counts on `main` (2026-12-24):
  - `actions`: 10
  - `editing`: 5
  - `entry`: 7
  - `errors`: 12
  - `evaluation`: 9
  - `grammar`: 7
  - `state`: 5
  - `streaming`: 4
  - Total: **59 cases**.
- `library.json`: `root: "Stack"`, twelve components, one custom function `@Upper(text)`, one custom action `@CopyToClipboard(text)`. Positional prop order = key order in `$defs`; bindable props are documented by convention (signature prints `$binding<string>`).
- Two check levels:
  1. **Program**: parser + evaluator produces canonical JSON (`root`, `errors`, `unresolved`, `orphans`, `incomplete`, optional `state`/`statements`) compared via defined rules (`errors` multiset, unresolved/orphans sets, rest exact; streaming and batch parse must both match).
  2. **Interaction**: cases with `interactions.json` need a renderer/action runner; replay click/type/tool interactions and compare host events and final state.
- Reference runners live in `packages/lang-core/src/__tests__/conformance.test.ts` and `packages/react-lang/src/__tests__/conformance.interactions.test.tsx`; `OPENUI_FIXTURES` overrides the fixture directory.
- The suite contains only cases the reference implementation passes; a new case arrives with the implementation fix.

## Licensing / attribution

- Upstream repo is MIT (`LICENSE`: "Copyright (c) 2011-2024 Thesys Inc.").
- Vendored spec docs and fixtures must carry the MIT license/notice; `NOTICE` should attribute Thesys Inc. / OpenUI.

## What adopting 1.0 baseline vs 1.1+ requires

- **1.0 baseline**: all three docs at the 1.0 spec commit/fixture set (`06ecd41` era) plus `spec/fixtures/1.0/` (59 cases) is a self-consistent, testable contract. Most fixtures exercise language/runtime semantics; prompt generation has no fixtures (`prompt.md` sections note "Fixtures: none in `spec/fixtures/1.0/`").
- **Current main / 1.1**: `language.md` has 1.1 changes not covered by a `1.1` fixture suite (e.g. the 1.1 commit and later 2026-12-22 prompt-description change). Adopting it now means tracking a moving target, mixing 1.1 language with 1.0 prompt/overview and 1.0 fixtures.
- Practical implication for CrabUI: target **1.0 docs + fixtures as the conformance baseline**, pin a specific upstream commit, and track 1.1 language diffs separately. Do not claim 1.1 compliance until a 1.1 fixture suite exists upstream and CrabUI passes it. This matches `docs/design.md` ("target `1.0` fixtures first, keep changes isolated and tracked").
