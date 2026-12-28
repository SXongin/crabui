# `crabui prompt` system prompt

`crabui prompt` prints raw system prompt text to stdout for the built-in Feishu
library by default or a custom `LibrarySpec` JSON with `--library`, honoring
optional tool descriptors with `--tools` and prompt flags; errors go to stderr
with exit `1` for input/library/tools failures and exit `2` for usage or
conflicting-flag errors.

## Sub-features

- `prompt-default` prints the built-in Feishu system prompt as raw text on stdout
  with the Feishu card rules included and empty stderr.
- `prompt-library` loads a custom `LibrarySpec` JSON with `--library` and prints
  the core prompt without Feishu rules.
- `prompt-tools` loads a strict JSON tool descriptor array with `--tools`, adds
  the `## Available Tools` section and Feishu tool rules, and suppresses them
  with `--no-tool-calls`.
- `prompt-flags` maps the paired tri-state `--tool-calls`/`--no-tool-calls` and
  `--bindings`/`--no-bindings` flags and the positive `--builtin-functions`,
  `--edit-mode`, and `--inline-mode` flags; conflicting pairs exit `2`.
- `prompt-errors` reports unreadable libraries and malformed tools JSON as
  compiler-style stderr errors with exit `1` and empty stdout.

## How to get to it (user POV)

- Run `crabui prompt [OPTIONS]` from a shell.
- Use `--library <PATH>` for a custom library, `--tools <FILE>` for tool
  descriptors, the paired tri-state flags, and the positive mode flags described
  by `crabui prompt --help`.

## Driving it with verify-crabui

Preconditions:

- `BIN` is a freshly built binary from `Launch`, `HOME` and the `XDG_*`
  variables point inside `$RUN_DIR`, and `$RUN_DIR/work` is the current empty
  working directory.
- `$EVIDENCE` exists outside the repository.

Create the fixtures in the empty working directory:

```sh
cat > prompt-library.json <<'EOF'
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
cat > prompt-tools.json <<'EOF'
[
  {
    "name": "search",
    "description": "Search the catalog"
  },
  {
    "name": "fetch_orders",
    "description": "Fetch orders",
    "input_schema": {
      "type": "object",
      "properties": {
        "status": {
          "type": "string"
        }
      },
      "required": ["status"]
    },
    "output_schema": {
      "type": "object",
      "properties": {
        "orders": {
          "type": "array"
        }
      }
    },
    "annotations": {
      "readOnlyHint": true
    }
  }
]
EOF
cat > prompt-invalid-tools.json <<'EOF'
[{"name": "search",
EOF
```

- **Default Feishu prompt.** Run
  `"$BIN" prompt > "$EVIDENCE/cli-prompt-default.stdout" 2> "$EVIDENCE/cli-prompt-default.stderr"; echo $? > "$EVIDENCE/cli-prompt-default.exit"`.
  Exit code is `0`; stderr is empty; stdout starts with
  `You are an assistant that replies using openui-lang` and contains
  `## Additional Rules`, `Write every statement on its own top-level line`, and
  no `## Built-in Functions`, `## Edit Mode`, `## Inline Mode`,
  `## Queries and Mutations`, or `## Available Tools` sections.
- **Custom library prompt.** Run
  `"$BIN" prompt --library prompt-library.json > "$EVIDENCE/cli-prompt-library.stdout" 2> "$EVIDENCE/cli-prompt-library.stderr"; echo $? > "$EVIDENCE/cli-prompt-library.exit"`.
  Exit code is `0`; stderr is empty; stdout contains `Box(children: Label[])`
  and `Label(text: string)`; stdout contains neither the Feishu rule line
  `Write every statement on its own top-level line` nor `## Additional Rules`.
- **Tools JSON and Feishu tool rules.** Run
  `"$BIN" prompt --tools prompt-tools.json > "$EVIDENCE/cli-prompt-tools.stdout" 2> "$EVIDENCE/cli-prompt-tools.stderr"; echo $? > "$EVIDENCE/cli-prompt-tools.exit"`.
  Exit code is `0`; stderr is empty; stdout contains `## Available Tools`,
  `- search`, `Search the catalog`, `fetch_orders`,
  `Annotations: {"readOnlyHint":true}`, and the two Feishu tool rules
  `Reference Query results using the exact field names from each tool's output signature`
  and `When a Select feeds a Mutation argument that needs an id`.
- **Disabled tool calls suppress tools.** Run
  `"$BIN" prompt --tools prompt-tools.json --no-tool-calls > "$EVIDENCE/cli-prompt-tools-disabled.stdout" 2> "$EVIDENCE/cli-prompt-tools-disabled.stderr"; echo $? > "$EVIDENCE/cli-prompt-tools-disabled.exit"`.
  Exit code is `0`; stderr is empty; stdout contains no `## Available Tools`
  section and no `Reference Query results` rule, and matches the default prompt
  output for this fixture.
- **Tool calls on with bindings off.** Run
  `"$BIN" prompt --tool-calls --no-bindings > "$EVIDENCE/cli-prompt-tool-calls-no-bindings.stdout" 2> "$EVIDENCE/cli-prompt-tool-calls-no-bindings.stderr"; echo $? > "$EVIDENCE/cli-prompt-tool-calls-no-bindings.exit"`.
  Exit code is `0`; stderr is empty; stdout contains `## Queries and Mutations`
  and `## Built-in Functions`, and contains no `$name = default` state
  declaration rule or `Props typed` binding guidance.
- **No tool calls with bindings on.** Run
  `"$BIN" prompt --no-tool-calls --bindings > "$EVIDENCE/cli-prompt-no-tool-calls-bindings.stdout" 2> "$EVIDENCE/cli-prompt-no-tool-calls-bindings.stderr"; echo $? > "$EVIDENCE/cli-prompt-no-tool-calls-bindings.exit"`.
  Exit code is `0`; stderr is empty; stdout contains the `$name = default`
  state declaration rule, `Props typed` binding guidance, and
  `## Built-in Functions`, and contains no `## Queries and Mutations` section.
- **Positive mode flags.** Run
  `"$BIN" prompt --builtin-functions --edit-mode --inline-mode > "$EVIDENCE/cli-prompt-positive-flags.stdout" 2> "$EVIDENCE/cli-prompt-positive-flags.stderr"; echo $? > "$EVIDENCE/cli-prompt-positive-flags.exit"`.
  Exit code is `0`; stderr is empty; stdout contains `## Built-in Functions`,
  `## Edit Mode`, and `## Inline Mode`.
- **Conflicting paired flags.** Run
  `"$BIN" prompt --tool-calls --no-tool-calls > "$EVIDENCE/cli-prompt-conflict-tool-calls.stdout" 2> "$EVIDENCE/cli-prompt-conflict-tool-calls.stderr"; echo $? > "$EVIDENCE/cli-prompt-conflict-tool-calls.exit"`
  and
  `"$BIN" prompt --bindings --no-bindings > "$EVIDENCE/cli-prompt-conflict-bindings.stdout" 2> "$EVIDENCE/cli-prompt-conflict-bindings.stderr"; echo $? > "$EVIDENCE/cli-prompt-conflict-bindings.exit"`.
  Both exit `2`; both stdout files are empty; each stderr contains its pair of
  conflicting flags, `error:`, and `Usage:`.
- **Malformed tools JSON.** Run
  `"$BIN" prompt --tools prompt-invalid-tools.json > "$EVIDENCE/cli-prompt-invalid-tools.stdout" 2> "$EVIDENCE/cli-prompt-invalid-tools.stderr"; echo $? > "$EVIDENCE/cli-prompt-invalid-tools.exit"`.
  Exit code is `1`; stdout is empty; stderr contains
  `error[tools-error]: failed to parse tools JSON`, `--> prompt-invalid-tools.json`,
  and `hint:`.
- **Missing custom library.** Run
  `"$BIN" prompt --library missing-library.json > "$EVIDENCE/cli-prompt-missing-library.stdout" 2> "$EVIDENCE/cli-prompt-missing-library.stderr"; echo $? > "$EVIDENCE/cli-prompt-missing-library.exit"`.
  Exit code is `1`; stdout is empty; stderr contains
  `error[library-error]: failed to read library file`, `--> missing-library.json`,
  and `hint:`.
- **Proof.** Keep the stdout, stderr, and exit-code files in `$EVIDENCE` and
  record the feature ID (`cli-prompt`) with each evidence path.

## Gotchas

- Stdout is raw prompt text, not JSON; do not parse it as a JSON document.
- Without `--library`, the prompt includes the fixed Feishu rules and
  `## Additional Rules`; with `--library`, only the core prompt is generated and
  no Feishu card or Feishu tool rules are added.
- `--library` and `--tools` are always filesystem paths; `-` is never stdin for
  them.
- The paired flags are tri-state: omitting both keeps automatic behavior, and
  supplying both sides is a usage error (exit `2`, empty stdout).
- `--tools` is strict: unknown fields, wrong types, malformed JSON, and `null`
  optional fields fail with exit `1` and empty stdout.
- Prompt sections and rule lines may evolve; assert the documented headers,
  rule lines, and absences rather than the full prompt byte-for-byte.
- Build and invoke the binary as `crabui` (`target/debug/crabui`), not
  `crabui-cli`.
