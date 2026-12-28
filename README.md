# CrabUI

**A headless Rust engine for [OpenUI Lang](https://github.com/thesysdev/openui): parse, evaluate, and compile generated UI to native platform payloads.**

> Status: `0.1.0` — core engine and Feishu channel implemented. `crabui-cli`
> ships implemented and pre-release at `0.0.1` (`validate`, `render`, `prompt`);
> `crabui-a2ui` remains a `0.0.1` name-reservation placeholder.

CrabUI takes the OpenUI 1.0 specification (`spec/language.md` +
`spec/prompt.md` + conformance fixtures) as its contract. The vendored 1.0
program and interaction fixtures pass with an empty xfail manifest.

| Crate | Version | Role |
| --- | --- | --- |
| [`crabui`](crates/crabui) | `0.1.0` | Core engine: library/prompt, streaming parser, evaluator, `$state`, actions/forms, host-driven effects, canonical serialization |
| [`crabui-channel-feishu`](crates/crabui-channel-feishu) | `0.1.0` | Compiles OpenUI Lang programs to Feishu/Lark Card JSON 2.0, normalizes callbacks, and runs per-message sessions |
| [`crabui-a2ui`](crates/crabui-a2ui) | `0.0.1` | Placeholder for the standard A2UI v1.0 wire adapter (planned) |
| [`crabui-cli`](crates/crabui-cli) | `0.0.1` | Stateless `crabui` CLI: validate OpenUI Lang, render Feishu Card JSON 2.0, and generate system prompts (implemented; pre-release) |

## Quick example

```rust
use crabui_channel_feishu::{
    FeishuChannel, FeishuConfig, PromptOptions, feishu_system_prompt, validate_feishu,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let prompt = feishu_system_prompt(&PromptOptions::default());
    assert!(prompt.contains("Feishu"));

    let channel = FeishuChannel::new(FeishuConfig::default())?;
    let (mut session, _) = channel.open_streaming();
    let _preview = session.push_source(
        "header = Header(\"Hello\")\nroot = Root([header])\n",
    );
    let result = session.finish_source();
    validate_feishu(&result.card)?;
    assert!(result.diagnostics.is_empty());
    println!("{}", result.card.fallback_text());
    Ok(())
}
```

The host owns model calls, Feishu API delivery, persistence, callback
acknowledgement, and tool execution. See
[docs/host-integration.md](docs/host-integration.md) for the boundary and the
runnable `host_flow` example.

## CLI

`crabui-cli` installs the `crabui` binary with three stateless, offline
commands: `validate`, `render`, and `prompt`. **Pre-release note:** until the
unified `0.1.1` release ([#74](https://github.com/SXongin/crabui/issues/74)),
build from the workspace with `cargo install --path crates/crabui-cli`; the
deferred conformance fixture runner is tracked in
[#73](https://github.com/SXongin/crabui/issues/73).

```bash
crabui validate program.oui
crabui render --streaming - < program.oui
crabui prompt --tools tools.json --tool-calls
```

See [`crates/crabui-cli/README.md`](crates/crabui-cli/README.md) for options,
input/library rules, and the stdout/stderr/exit-code contract, and
[ADR 0012](docs/adr/0012-crabui-cli-surface-and-boundaries.md) for the
decisions.

## Design boundaries

- **Headless and transport-agnostic.** No HTTP, no Feishu transport, no storage
  service, no LLM client; hosts provide model calls, delivery, persistence and tools.
- **Host-driven effects.** Queries/mutations return effects for the host to
  execute; the core is free of network and async-runtime dependencies.
- **Single binary friendly.** Suitable for embedding in Rust hosts such as
  [cola](https://github.com/SXongin/cola).

## Compatibility

CrabUI follows pre-1.0 semantic versioning: `0.1.x` patch releases do not break
the public API, observable behavior, or the Rust 1.85 MSRV. Breaking changes
bump the minor version, raising the MSRV requires at least a minor bump, and an
OpenUI spec-baseline upgrade counts as breaking unless proven
behavior-neutral. See [ADR 0011](docs/adr/0011-release-versioning-docs-contribution-workflow.md)
and [CONTRIBUTING.md](CONTRIBUTING.md).

## Documentation

- [crabui on docs.rs](https://docs.rs/crabui)
- [crabui-channel-feishu on docs.rs](https://docs.rs/crabui-channel-feishu)
- [docs/design.md](docs/design.md) — architecture, crate boundaries, decisions, roadmap
- [docs/feishu.md](docs/feishu.md) — Feishu Card JSON 2.0 mapping, callbacks, limits, streaming
- [docs/host-integration.md](docs/host-integration.md) — host responsibilities, runnable host-flow example, and cola adoption checklist
- [crates/crabui-cli/README.md](crates/crabui-cli/README.md) — `crabui` CLI commands, options, and output contract
- [CONTRIBUTING.md](CONTRIBUTING.md) — workflow, verification loop, and contribution rules
- [AGENTS.md](AGENTS.md) — repo rules and conventions for coding agents

CrabUI is **unofficial** and not affiliated with Thesys Inc. or the OpenUI
project. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
