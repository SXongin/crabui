# CLI placeholder smoke

The `crabui-cli` binary prints a version and placeholder-status banner and
exits successfully while `crabui-cli` remains at `0.0.1`; this recipe proves the
built binary runs and keeps stdout/stderr contracts intact.

## Sub-features

- `cli-banner` prints the CrabUI version banner to stdout and exits `0`.
- `cli-stderr-clean` writes no diagnostics to stderr and leaves the working
  directory untouched.

## How to get to it (user POV)

- Run `cargo run -p crabui-cli` from the repository root, or run the built
  `target/debug/crabui-cli` binary directly.

## Driving it with verify-crabui

Preconditions:

- `BIN` is a freshly built binary from `Launch`.
- `RUN_DIR` is isolated as in `SKILL.md`, the working directory is an empty
  `$RUN_DIR/work`, and `$EVIDENCE` exists outside the repository.

- **Banner and exit code.** Run
  `"$BIN" > "$EVIDENCE/cli-placeholder.stdout" 2> "$EVIDENCE/cli-placeholder.stderr"`
  and save the exit code to `$EVIDENCE/cli-placeholder.exit`. Exit code is `0`;
  stdout is exactly `crabui 0.0.1 — placeholder; implementation in progress`
  followed by a newline; stderr is empty.
- **No side effects.** After the command, run `ls -A . > "$EVIDENCE/cli-placeholder.workdir"`
  from the empty working directory. The file is empty, proving the binary
  created no files or state in the working directory.
- **Proof.** Keep the stdout, stderr, exit-code, and workdir files in
  `$EVIDENCE`; record the feature ID and evidence paths.

## Gotchas

- This is a temporary `0.0.1` placeholder surface; when `crabui-cli` gains real
  subcommands in P3, update this feature file instead of preserving old
  expectations forever.
- The binary target is `crabui-cli`, not `crabui`; build and invoke
  `target/debug/crabui-cli`.
- The banner contains an em dash (`—`); compare the expected line literally in
  UTF-8 and do not locale-normalize it.
- `cargo run` may print build output to stderr; drive `BIN` directly when
  asserting clean stderr.
- `crabui-cli` stays explicitly versioned `0.0.1`, independent of the workspace
  `0.1.0` version; changing the CLI version requires updating the expected
  banner in this recipe.
