# crabui

Headless Rust engine for [OpenUI Lang](https://github.com/thesysdev/openui):
lossless `LibrarySpec` validation, deterministic system-prompt generation, the
`]]>openui:` message protocol, streaming parser and incremental editing,
expression evaluation, `$state`, forms/validation, action plans, and
query/mutation lifecycles as host-driven effects.

Part of [CrabUI](../../README.md). Version `0.1.0` targets the vendored OpenUI
1.0 baseline with all conformance fixtures passing and no network, transport,
async runtime, or UI dependency. See the
[API documentation](https://docs.rs/crabui), [design](../../docs/design.md),
[host integration](../../docs/host-integration.md), and the
[Feishu channel](../crabui-channel-feishu/README.md).

CrabUI is unofficial and not affiliated with Thesys Inc. or the OpenUI project.
