---
name: verify-crabui
description: "Recipe map for verifying the real CrabUI workspace and `crabui` CLI binary in isolated local runs. Read and driven by the verifier sub-agent dispatched by CrabUI's verification orchestration; do not drive it directly in the orchestrating session."
---

# Verify CrabUI

This skill is CrabUI's project-local verification **map**: what to verify and
what evidence proves it. The **driver** is the `verifier` sub-agent dispatched
by CrabUI's verification orchestration. An orchestrating session must use that
orchestration; if its client exposes no verifier dispatcher, stop and report
verification unavailable rather than running recipes directly. Never read this
map to drive the binary yourself. The verifier reads `features/README.md`, then
follows the matching feature file (or the dispatch's change-specific scope).
The map is written for that driver, not for a human.

The repository owns **what** to verify and **what evidence proves it**. The
user's host profile owns **which machine and tools** can drive it. Never put
machine names, addresses, credentials, or host-specific tool names in this
skill or its feature files.

## Verification tiers

- **Tier 0 — deterministic repo checks.** `AGENTS.md`'s "Verify" block (`cargo
  fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`). Always required for a PR that touches code; not a
  substitute for the tiers below.
- **Tier 1 — local real binary.** Build the real `crabui` binary (package
  `crabui-cli`) and drive a short-lived CLI command in an isolated `HOME`/XDG
  tree. No remote account, network service, or model provider is needed.
- **Tier 2 — real device or real service.** A user-facing path that needs a
  real host integration, desktop client, or browser. Use the host adapter named
  by the user's global host profile. If this host has no adapter or its health
  check fails, record `unavailable` or `skipped` with the unmet precondition;
  never report it as passed and never downgrade it to Tier 1. CrabUI is a
  headless library plus payload compiler today, so there is no Tier 2 recipe
  until a host-integrated surface lands.

## Launch

Run every check from the repository root. Capture the real shell variables
before isolating the app; evidence must outlive the run directory.

```sh
REAL_HOME="$HOME"
BIN="$PWD/target/debug/crabui"
EVIDENCE="${CRABUI_VERIFY_EVIDENCE:-$REAL_HOME/.cache/crabui/verify}/$(date +%Y%m%d-%H%M%S)"
RUN_DIR="$(mktemp -d "${TMPDIR:-/tmp}/crabui-verify.XXXXXX")"
mkdir -p "$EVIDENCE"
cargo build --locked --bin crabui
```

Isolate every local command so it cannot touch the user's real config, state,
cache, or shell completion files:

```sh
mkdir -p "$RUN_DIR/home" "$RUN_DIR/config" "$RUN_DIR/data" "$RUN_DIR/state" "$RUN_DIR/work"
cd "$RUN_DIR/work"
export HOME="$RUN_DIR/home"
export XDG_CONFIG_HOME="$RUN_DIR/config"
export XDG_DATA_HOME="$RUN_DIR/data"
export XDG_STATE_HOME="$RUN_DIR/state"
```

For short-lived CLI commands there is no server to keep alive: `Launch` means
the binary is built and each `Drive` step runs in its own isolated `RUN_DIR`.

Never start against the user's real config or a state directory owned by
another process.

## Doctor

Run this before a recipe:

```sh
test -x "$BIN"
"$BIN" --version
test "$HOME" != "$REAL_HOME"
```

If the binary is missing, run `cargo build --locked --bin crabui` before
proceeding. `"$BIN" --version` prints `crabui 0.0.1` (the pre-release CLI
package version) to stdout and exits `0`; keep this preflight read-only. The
`crabui-cli` package is implemented and pre-release at `0.0.1`; `crabui` and
`crabui-channel-feishu` ship as `0.1.0` libraries.

For Tier 2, first check the host adapter named by the user's global host
profile (desktop control, browser control, or SSH) and stop with a reported
`unavailable` if it is not healthy. Do not guess an adapter or invent a
selector.

## Drive

- Start from the baseline preconditions in `features/README.md`. If the
  dispatch names a feature, read that feature file and follow its literal
  recipe. If the dispatch names a **change-specific scope** (no feature file),
  derive literal commands for its stated observable from the requirement/diff,
  record them and their exit codes in the report, and never label it as a
  feature ID; the dispatch supplies the tier and observable (see `verify`).
- Use the literal commands from the feature file or the change-specific scope;
  quote every path. These protocols are POSIX shell; on Windows use Git
  Bash/WSL, or translate the environment setup to PowerShell and record which
  shell ran.
- Exercise the real user path. Do not replace a user action with an internal
  setter, a test-only endpoint, or a dry-run name without observing what it
  actually did.
- Capture the action and the resulting state, plus the side effect where one
  exists (file written, output emitted, exit code). A status line alone is not
  proof.
- Stop and report an unmet precondition or unavailable host adapter rather than
  weakening the journey to make it pass.

## Evidence

Write evidence under `$EVIDENCE`, outside the repository, for example:

```sh
"$BIN" --version > "$EVIDENCE/doctor.version" 2> "$EVIDENCE/doctor.stderr"
echo $? > "$EVIDENCE/doctor.exit"
```

Record the feature ID or `change-specific` scope, entry point, tier, command,
exit code, and evidence path for every proof. Save stdout, stderr, exit codes,
JSON snapshots, terminal transcripts, screenshots, and logs. Redact secrets,
tokens, and personal data before sharing. Never commit transient evidence to
the repository.

Cleanup removes scratch state but **never** `$EVIDENCE`; confirm the evidence
files still exist after cleanup.

## Cleanup

Only stop processes and remove directories this run created. Save the PID when
starting a long-lived process and kill that PID; never use process-name
matching or a port kill. Remove the isolated `RUN_DIR` and any remote scratch
checkout you created, but keep `$EVIDENCE` and any user artifacts you were asked
to retain.

```sh
# after stopping only the PID started by this run
rm -rf "$RUN_DIR"
test -n "$(find "$EVIDENCE" -type f -print -quit)"
```

## Helpers

This skill ships no script; the recipes are literal shell commands.
`crabui-cli` is implemented and pre-release at `0.0.1` (installed binary
`crabui`), while `crabui` and `crabui-channel-feishu` ship as `0.1.0` libraries.
The Tier 1 recipes cover `crabui validate`, `crabui render`, and `crabui
prompt`. Workspace gates are Tier 0 commands in `AGENTS.md`.

For keeping the feature map honest after code changes, use pstack's
`/maintain-verification-skill` when available.
