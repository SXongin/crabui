# `crabui render` Feishu Card JSON

`crabui render` compiles one raw OpenUI Lang `.oui` program to a plain Feishu
Card JSON 2.0 document on stdout with the built-in Feishu library, rendering
Ready mode by default and a Streaming preview with `--streaming`; diagnostics
go to stderr and error diagnostics exit `1` while still emitting the card.

## Sub-features

- `render-ready` prints a Ready Feishu Card JSON document to stdout with exit
  `0` and empty stderr for a valid program.
- `render-streaming` renders the Streaming preview path with `--streaming`
  instead of Ready mode, without finishing or running effects.
- `render-file-stdin` accepts a source file path or `-` for stdin with matching
  output.
- `render-diagnostics` writes warning diagnostics to stderr while exiting `0`,
  and error diagnostics to stderr with exit `1` while still printing the card.

## How to get to it (user POV)

- Run `crabui render <SOURCE> [--streaming]` from a shell.
- Pass a raw `.oui` file path as `<SOURCE>`, or pass `-` and feed the source on
  stdin.

## Driving it with verify-crabui

Preconditions:

- `BIN` is a freshly built binary from `Launch`, `HOME` and the `XDG_*`
  variables point inside `$RUN_DIR`, and `$RUN_DIR/work` is the current empty
  working directory.
- `$EVIDENCE` exists outside the repository.

Create the fixtures in the empty working directory:

```sh
cat > render-source.oui <<'EOF'
root = Root([Header("Weekly Summary"), Section("All systems operational.")])
EOF
cat > render-stream.oui <<'EOF'
root = Root([Section("A")])
root = Root([Section("B")
EOF
cat > render-invalid.oui <<'EOF'
root = Root([Unknown("x")])
EOF
cat > render-warning.oui <<'EOF'
page = Root([Section("Warning only")])
EOF
```

- **Ready card from a file.** Run
  `"$BIN" render render-source.oui > "$EVIDENCE/cli-render-ready-file.stdout" 2> "$EVIDENCE/cli-render-ready-file.stderr"; echo $? > "$EVIDENCE/cli-render-ready-file.exit"`.
  Exit code is `0`; stderr is empty; stdout is exactly
  `{"schema":"2.0","config":{"update_multi":true},"header":{"title":{"tag":"plain_text","content":"Weekly Summary"},"template":"blue"},"body":{"elements":[{"tag":"markdown","content":"All systems operational."}]}}`.
- **Ready card from stdin.** Run
  `"$BIN" render - < render-source.oui > "$EVIDENCE/cli-render-ready-stdin.stdout" 2> "$EVIDENCE/cli-render-ready-stdin.stderr"; echo $? > "$EVIDENCE/cli-render-ready-stdin.exit"`.
  Exit code is `0`; stderr is empty; stdout matches the Ready file card exactly.
- **Streaming preview.** Run
  `"$BIN" render --streaming render-stream.oui > "$EVIDENCE/cli-render-streaming.stdout" 2> "$EVIDENCE/cli-render-streaming.stderr"; echo $? > "$EVIDENCE/cli-render-streaming.exit"`.
  Exit code is `0`; stderr is empty; stdout is exactly
  `{"schema":"2.0","config":{"update_multi":true},"body":{"elements":[{"tag":"markdown","content":"A"}]}}`.
- **Ready contrast for the streaming fixture.** Run
  `"$BIN" render render-stream.oui > "$EVIDENCE/cli-render-stream-ready.stdout" 2> "$EVIDENCE/cli-render-stream-ready.stderr"; echo $? > "$EVIDENCE/cli-render-stream-ready.exit"`.
  Exit code is `0`; stderr is empty; stdout is exactly
  `{"schema":"2.0","config":{"update_multi":true},"body":{"elements":[{"tag":"markdown","content":"B"}]}}`,
  distinct from the `--streaming` preview.
- **Failing diagnostic still emits the card.** Run
  `"$BIN" render render-invalid.oui > "$EVIDENCE/cli-render-invalid.stdout" 2> "$EVIDENCE/cli-render-invalid.stderr"; echo $? > "$EVIDENCE/cli-render-invalid.exit"`.
  Exit code is `1`; stdout is exactly
  `{"schema":"2.0","config":{"update_multi":true},"body":{"elements":[{"tag":"markdown","content":"…"}]}}`;
  stderr contains `error[unknown-component]:`, `--> statement root, component Unknown`, and `hint:`.
- **Warning-only diagnostic exits zero.** Run
  `"$BIN" render render-warning.oui > "$EVIDENCE/cli-render-warning.stdout" 2> "$EVIDENCE/cli-render-warning.stderr"; echo $? > "$EVIDENCE/cli-render-warning.exit"`.
  Exit code is `0`; stderr contains `warning[no-root]: no root statement; using
  the fallback root component`; stdout is exactly
  `{"schema":"2.0","config":{"update_multi":true},"body":{"elements":[{"tag":"markdown","content":"Warning only"}]}}`.
- **Proof.** Keep the stdout, stderr, and exit-code files in `$EVIDENCE` and
  record the feature ID (`cli-render`) with each evidence path.

## Gotchas

- `render` always uses the built-in Feishu library; passing `--library` is a
  usage error (exit `2`) and `render` takes no library option.
- Stdout is the plain Card JSON document, not a JSON result envelope.
- Error diagnostics exit `1` but the fallback card is still emitted on stdout;
  inspect both stdout and stderr plus the exit code.
- `--streaming` renders the Streaming preview path and does not finish the
  program; the incomplete trailing statement fixture intentionally produces a
  different preview from Ready mode.
- The fallback card contains the Unicode ellipsis `…` (U+2026); compare it in
  UTF-8 without locale normalization.
- Build and invoke the binary as `crabui` (`target/debug/crabui`), not
  `crabui-cli`.
