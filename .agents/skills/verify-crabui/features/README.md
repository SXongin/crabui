# CrabUI verification map

This directory is the maintained source for verifying CrabUI's user-facing
behavior. Read this index before driving the app, then use the matching feature
file as the recipe (or the dispatch's change-specific scope when no feature
matches).

These recipes are read and driven by the `verifier` sub-agent dispatched by
CrabUI's verification orchestration, never directly by the orchestrating
session. When no feature below matches a concrete requested verification, that
orchestration passes the `verifier` a change-specific scope instead of
stretching a feature recipe.

## Baseline preconditions

- Build the real binary once from the repository root:
  `cargo build --locked --bin crabui`, then set
  `BIN="$PWD/target/debug/crabui"`.
- Use a disposable `RUN_DIR` with `HOME`, `XDG_CONFIG_HOME`,
  `XDG_DATA_HOME`, and `XDG_STATE_HOME` pointing inside it. Keep evidence outside
  both the repository and `RUN_DIR` (see `SKILL.md`, **Evidence**).
- Run from an empty directory inside `RUN_DIR` so no stray files leak into a
  recipe.
- For Tier 1 no remote account, network service, or model provider is required.
- For Tier 2 the user's global host profile supplies the concrete machine,
  browser/desktop/SSH adapter, and runtime paths. If that profile or its health
  check is unavailable, report the Tier 2 path as `unavailable`/`skipped`; do
  not mark it passed through Tier 1.

## Driving conventions

- Start every recipe from the baseline state unless its preconditions say
  otherwise.
- Treat every command as literal and quote every path.
- Commands are POSIX shell. On Windows run them from Git Bash/WSL or translate
  the environment setup to PowerShell and record which shell ran.
- Write large output to a file; do not pipe it to `head` (the writer can panic
  on a broken pipe).
- For Tier 2 use the host adapter's stable handles (accessibility names,
  accessible roles, exact prompt strings) rather than screen coordinates or tab
  order. Never kill processes by name.
- Never point a recipe at the user's real configuration or state directory.

## Proof and skip reporting

- CLI proof includes the command, stdout, stderr, and exit code.
- UI proof includes a screenshot or snapshot with the app/chat identity visible
  and the state before and after the action.
- Mutation proof includes a read-only second view of the stored value or side
  effect (file, command output, log line, state file).
- Record the feature ID or `change-specific` scope, entry point, tier, and
  evidence path with every artifact. Redact secrets, tokens, and personal data.
- Report an unreachable path with the attempted command and the unmet
  precondition. Do not report a skipped entry point as verified through a
  different path.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph describing the
user-visible behavior. It then uses exactly four H2 sections in this order:

1. `Sub-features` lists short IDs with one line for each behavior.
2. `How to get to it (user POV)` lists every user entry point.
3. `Driving it with verify-crabui` starts with `Preconditions:` and uses labeled
   bullets pairing each user action with an exact command and observable result.
4. `Gotchas` lists traps that can waste or invalidate a verification run.

Keep implementation details out of the map. Name only user paths, stable
handles, required state, commands, and observable proof.

## Features

- [`crabui validate`](./cli-validate.md) covers file/stdin programs, custom
  `--library` validation, warning-only success, and failing reports/errors.
- [`crabui render`](./cli-render.md) covers Ready and `--streaming` Feishu card
  JSON from file/stdin sources, stderr diagnostics, and exit codes.
- [`crabui prompt`](./cli-prompt.md) covers the default Feishu prompt,
  `--library`, `--tools`, tri-state and positive flags, and error cases.

`crabui` and `crabui-channel-feishu` ship as `0.1.0` libraries; `crabui-cli` is
implemented and pre-release at `0.0.1` with installed binary `crabui`. Add a
feature file here when another real user-facing CLI command, host-integrated
surface, or A2UI/CLI editing flow lands; update this list as surfaces change.
