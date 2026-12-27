# CrabUI

**A headless Rust engine for [OpenUI Lang](https://github.com/thesysdev/openui): parse, evaluate, and compile generated UI to native platform payloads.**

> Status: `0.0.1` — **name-reservation placeholder**. The crates are registered
> on crates.io while the implementation is being built in the open. The API is
> not implemented yet.

CrabUI takes the OpenUI specification (`spec/language.md` + `spec/prompt.md` +
conformance fixtures) as its contract and provides:

| Crate | Role |
| --- | --- |
| [`crabui`](crates/crabui) | Core engine: streaming parser, evaluator, `$state`, actions/forms, prompt generation, host-driven effects |
| [`crabui-channel-feishu`](crates/crabui-channel-feishu) | Compiles OpenUI Lang programs to Feishu/Lark Card JSON 2.0 and normalizes card callbacks |
| [`crabui-a2ui`](crates/crabui-a2ui) | Exports evaluated surfaces as standard A2UI v1.0 wire messages (planned) |
| [`crabui-cli`](crates/crabui-cli) | CLI for validating programs, rendering cards, and running conformance fixtures (planned) |

Design boundaries:

- **Headless and transport-agnostic.** No HTTP, no Feishu transport, no storage
  service, no LLM client; hosts provide model calls, delivery, persistence and tools.
- **Host-driven effects.** Queries/mutations return effects for the host to
  execute; the core is free of network and async-runtime dependencies.
- **Single binary friendly.** Suitable for embedding in Rust hosts such as
  [cola](https://github.com/SXongin/cola).

## Documentation

- [docs/design.md](docs/design.md) — architecture, crate boundaries, decisions, roadmap
- [docs/feishu.md](docs/feishu.md) — Feishu Card JSON 2.0 mapping, callbacks, limits, streaming
- [docs/host-integration.md](docs/host-integration.md) — host responsibilities, runnable host-flow example, and cola adoption checklist
- [AGENTS.md](AGENTS.md) — repo rules and conventions for coding agents

CrabUI is **unofficial** and not affiliated with Thesys Inc. or the OpenUI
project. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
