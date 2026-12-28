# `crabui validate` JSON report

`crabui validate` parses and evaluates one raw OpenUI Lang `.oui` program
against the built-in Feishu library or a custom `LibrarySpec` JSON file, prints
a JSON report to stdout, and exits nonzero when the program is invalid or the
input/library cannot be read.

## Sub-features

- `validate-file-stdin` accepts a source file path or `-` for stdin and produces
  the same JSON report for both.
- `validate-reports` prints `{valid, diagnostics, unresolved, orphans,
  incomplete}`; failing diagnostics exit `1`, while warning-only diagnostics
  keep `valid` true and exit `0`.
- `validate-library` loads a custom `LibrarySpec` JSON with `--library` and
  validates against its components instead of the built-in Feishu library.
- `validate-errors` reports unreadable source files and invalid libraries as
  compiler-style stderr errors with exit `1` and empty stdout.

## How to get to it (user POV)

- Run `crabui validate <SOURCE> [--library <PATH>]` from a shell.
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
cat > validate-valid.oui <<'EOF'
root = Root([Header("Weekly Summary"), Section("All systems operational.")])
EOF
cat > validate-invalid.oui <<'EOF'
root = Root([Unknown("x")])
EOF
cat > validate-warning.oui <<'EOF'
page = Root([Section("Warning only")])
EOF
cat > validate-custom-library.json <<'EOF'
{
  "id": "custom",
  "version": "1.0.0",
  "root": "Box",
  "schema": {
    "properties": {
      "Box": { "$ref": "#/$defs/Box" },
      "Label": { "$ref": "#/$defs/Label" }
    },
    "$defs": {
      "Box": {
        "type": "object",
        "description": "A box",
        "properties": {
          "children": {
            "type": "array",
            "items": { "anyOf": [{ "$ref": "#/$defs/Label" }] }
          }
        },
        "required": ["children"]
      },
      "Label": {
        "type": "object",
        "properties": {
          "text": { "type": "string" }
        },
        "required": ["text"]
      }
    }
  },
  "components": {
    "Box": { "signature": "Box(children: Label[])", "description": "A box" },
    "Label": { "signature": "Label(text: string)", "description": "A label" }
  }
}
EOF
cat > validate-custom-valid.oui <<'EOF'
root = Box([Label("Hi")])
EOF
```

- **Valid program from a file.** Run
  `"$BIN" validate validate-valid.oui > "$EVIDENCE/cli-validate-valid-file.stdout" 2> "$EVIDENCE/cli-validate-valid-file.stderr"; echo $? > "$EVIDENCE/cli-validate-valid-file.exit"`.
  Exit code is `0`; stderr is empty; stdout is exactly
  `{"valid":true,"diagnostics":[],"unresolved":[],"orphans":[],"incomplete":false}`.
- **Valid program from stdin.** Run
  `"$BIN" validate - < validate-valid.oui > "$EVIDENCE/cli-validate-valid-stdin.stdout" 2> "$EVIDENCE/cli-validate-valid-stdin.stderr"; echo $? > "$EVIDENCE/cli-validate-valid-stdin.exit"`.
  Exit code is `0`; stderr is empty; stdout matches the file report exactly.
- **Failing diagnostic report.** Run
  `"$BIN" validate validate-invalid.oui > "$EVIDENCE/cli-validate-invalid.stdout" 2> "$EVIDENCE/cli-validate-invalid.stderr"; echo $? > "$EVIDENCE/cli-validate-invalid.exit"`.
  Exit code is `1`; stderr is empty; stdout is a JSON report with
  `"valid":false`, a diagnostic containing `"code":"unknown-component"` and
  `"component":"Unknown"`, and empty `unresolved`/`orphans`.
- **Warning-only report.** Run
  `"$BIN" validate validate-warning.oui > "$EVIDENCE/cli-validate-warning.stdout" 2> "$EVIDENCE/cli-validate-warning.stderr"; echo $? > "$EVIDENCE/cli-validate-warning.exit"`.
  Exit code is `0`; stderr is empty; stdout has `"valid":true` with a
  `"severity":"warning"` diagnostic and `"code":"no-root"`.
- **Custom library accepts its component.** Run
  `"$BIN" validate validate-custom-valid.oui --library validate-custom-library.json > "$EVIDENCE/cli-validate-custom-valid.stdout" 2> "$EVIDENCE/cli-validate-custom-valid.stderr"; echo $? > "$EVIDENCE/cli-validate-custom-valid.exit"`.
  Exit code is `0`; stderr is empty; stdout is the valid report
  `{"valid":true,"diagnostics":[],"unresolved":[],"orphans":[],"incomplete":false}`.
- **Custom library rejects a component outside its spec.** Run
  `"$BIN" validate validate-valid.oui --library validate-custom-library.json > "$EVIDENCE/cli-validate-custom-invalid.stdout" 2> "$EVIDENCE/cli-validate-custom-invalid.stderr"; echo $? > "$EVIDENCE/cli-validate-custom-invalid.exit"`.
  Exit code is `1`; stderr is empty; stdout has `"valid":false`, an
  `"unknown-component"` diagnostic for `"component":"Root"` with
  `Available components: Box, Label`, and `"unresolved":[]`.
- **Missing source file.** Run
  `"$BIN" validate validate-missing.oui > "$EVIDENCE/cli-validate-missing-source.stdout" 2> "$EVIDENCE/cli-validate-missing-source.stderr"; echo $? > "$EVIDENCE/cli-validate-missing-source.exit"`.
  Exit code is `1`; stdout is empty; stderr contains
  `error[input-error]: failed to read source file`, `--> validate-missing.oui`,
  and `hint:`.
- **Proof.** Keep the stdout, stderr, and exit-code files in `$EVIDENCE` and
  record the feature ID (`cli-validate`) with each evidence path.

## Gotchas

- Diagnostic failures are reported in the stdout JSON report with exit `1` and
  empty stderr; input/library failures are compiler-style stderr errors with
  exit `1` and empty stdout.
- Warning-only diagnostics do not invalidate a program: `valid` stays `true` and
  the exit code is `0`.
- `--library` is always a filesystem path (never stdin), and `-` is only stdin
  for `<SOURCE>`.
- Raw `.oui` source only: message-protocol envelopes are not accepted.
- Build and invoke the binary as `crabui` (`target/debug/crabui`), not
  `crabui-cli`.
