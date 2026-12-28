# crabui-channel-feishu

Feishu (Lark) Card JSON 2.0 channel compiler and callback normalizer for
[CrabUI](../../README.md) / OpenUI Lang. Version `0.1.0`; API documentation is
on [docs.rs](https://docs.rs/crabui-channel-feishu).

This crate implements the Feishu payload compiler, interaction normalizer, and
per-message session API:

- **Library, profile, and prompt** — `feishu_library()` exposes the 24-component
  Feishu vocabulary; `feishu_profile()` defines the runtime form/field mapping;
  `feishu_system_prompt(&PromptOptions)` generates the Feishu system prompt and
  composes with caller tools, preamble, examples, and rules.
- **Channel and sessions** — `FeishuConfig` configures tools, custom functions,
  and limits; `FeishuChannel` opens `FeishuSession`s in Streaming or Ready mode;
  `RenderResult` returns the compiled `FeishuCard`, updated `MessageRecord`,
  effects, events, diagnostics, and form descriptors. Sessions support
  `open_streaming`, `push_source`, `finish_source`, `replace_source`,
  `open_ready(&MessageRecord)`, `apply_interaction` (plus `apply_action` and
  `submit_form` sugar), and `dispatch_command`.
- **Callback decoding** — `decode_card_action(&payload, &forms)` normalizes
  card action callbacks into `Interaction` values (button, select, numeric
  input, and form submit with field-name patches, filtering, and coercion),
  returning deterministic `CallbackError` values for malformed payloads.
- **Card validation** — `validate_feishu(&FeishuCard)` checks the Card JSON 2.0
  envelope, element whitelist, unique names, form structure, table/chart caps,
  `element_id` rules, and the compact 30,000-byte size limit. `FeishuCard`
  exposes JSON access and `fallback_text()` for notifications.

## Host boundary

The crate is a payload compiler and interaction normalizer, not a transport or
store. The host owns model calls, Feishu API delivery and card patching,
credentials, callback acknowledgement within 3 seconds, preview debounce,
persisted `MessageRecord` storage keyed by chat + message id, live sessions in
memory, tool execution, refresh timers, host-event formatting, and user-facing
error copy. Only `MessageRecord { source, state }` is persisted; there is no
storage trait or cache.

See the [host integration guide](../../docs/host-integration.md) and the
std-only runnable example
[`examples/host_flow.rs`](examples/host_flow.rs) (`cargo run -p
crabui-channel-feishu --example host_flow --locked`).

CrabUI is unofficial and not affiliated with Thesys Inc. or the OpenUI project.
