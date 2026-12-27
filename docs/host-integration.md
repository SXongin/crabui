# Host integration guide

`crabui-channel-feishu` is a Card JSON 2.0 payload compiler and callback
normalizer, not a transport, store, timer, or model client. It turns OpenUI Lang
source into a `FeishuCard`, normalizes `card.action.trigger` payloads into
`Interaction`s, and re-renders deterministically through a per-message
`FeishuSession`. The host owns every external side effect.

This guide maps the host-owned responsibilities from
[ADR 0008](adr/0008-feishu-channel-runtime-callbacks-host-boundary.md) and
[ADR 0006](adr/0006-public-api-shape.md) to the public API. The runnable,
standard-library-only companion is
[`crates/crabui-channel-feishu/examples/host_flow.rs`](../crates/crabui-channel-feishu/examples/host_flow.rs).

## Host-owned responsibilities

| Responsibility | Boundary and API |
| --- | --- |
| Message record persistence | Persist only `MessageRecord { source, state }` from `RenderResult.record` (or `FeishuSession::record()`), keyed by **chat id + message id** in the host's own store. `MessageRecord` is serializable; the crate has no store trait, cache, or storage implementation. `MessageRecord::new(source)` creates a fresh record. |
| Live session map | Keep live `FeishuSession` values in memory, keyed by the same chat + message identity. Open a new message with `FeishuChannel::open_streaming()`, or reopen a persisted message with `FeishuChannel::open_ready(&record)`. Evict idle sessions freely; the record has everything needed to reopen. |
| Callback decode and synchronous apply | On a `card.action.trigger` callback, call `decode_card_action(&payload, &forms)` using the `FormSpec`s from the message's latest `RenderResult`. Decode, look up (or `open_ready`) the session, call `apply_interaction`, persist the returned record, and schedule the card update **synchronously before the Feishu 3-second ack deadline**. `CallbackError` rejects malformed payloads; malformed interactions return the unchanged card with a one-shot `runtime-error` diagnostic. |
| Preview debounce | During model streaming, call `FeishuSession::push_source` with each chunk and render the Streaming snapshot. Previews are quiet: no effects, no events, no refresh schedules, and interactions/commands are rejected. The host debounces delivery (~500 ms, for example 500 ms–1 s), may skip unchanged cards, and calls `finish_source` for the final Ready card. The crate ships no debounce helper or timer. |
| Tool execution and `ResolveTool` | `RenderResult.effects` contains `HostEffect::ToolCall(ToolRequest)` with `request_id`, `tool`, `arguments`, and `kind` (`Query` or `Mutation`). Execute the tool in the host and feed `ToolOutcome::Success` or `ToolOutcome::Error` back through `Command::ResolveTool { request_id, outcome }` via `dispatch_command`. Loop on any new effects/events the resolution produces. |
| Refresh timers | `HostEffect::Refresh(RefreshSchedule)` gives `query()`, `generation()`, and `interval_seconds()`. The host owns the timer for each schedule and, when it fires, calls `dispatch_command(Command::Refresh { query })`. Replace the timer when a newer generation arrives and cancel it when the message is replaced or closed. |
| Host-event formatting | `RenderResult.events` holds `HostEvent` values with `HostEventKind::ContinueConversation { message, context }`, `HostEventKind::OpenUrl { url }`, or `HostEventKind::CustomAction { name, params }`. Each event also carries `form_name()` and the `form_state()` snapshot. Format these into the next model turn, URL opening, or host custom action; the crate owns no model conversation format. |
| Card send/patch | Validate every `RenderResult.card` with `validate_feishu(&card)` before delivery, then send or patch `card.as_json()` (or serialize the `FeishuCard` directly) as an `interactive` message through the host's Feishu client. Previews and interaction results patch the same message in place. Delivery, retries, credentials, tokens, and CardKit calls stay host-side. |
| `fallback_text()` notifications | Use `FeishuCard::fallback_text()` for notification text, toast fallbacks, or non-card summaries. It is sanitized, truncated to 200 characters, and falls back to `…`; the host never needs to parse card JSON for notification copy. |
| Diagnostics and user-facing copy | `RenderResult.diagnostics` carries the full snapshot diagnostics plus any one-shot channel diagnostic. The channel never emits hardcoded English error cards or locale copy; map diagnostic codes to host-owned user-facing messages and log the rest. |

Keep the model-facing side aligned with the same configuration: build the system
prompt with `feishu_system_prompt(&PromptOptions)` using the same tool
descriptors that populate `FeishuConfig.tools` (`ToolCatalog`), and feed
formatted `HostEvent`s back to the model conversation. Capture the `forms` from
the latest `RenderResult` wherever callbacks are decoded for that message.

## Reading the runnable example

The example at
[`crates/crabui-channel-feishu/examples/host_flow.rs`](../crates/crabui-channel-feishu/examples/host_flow.rs)
is a `std`-only script with assertions (no async runtime, HTTP client, or new
dependency). Run it directly with:

```bash
cargo run -p crabui-channel-feishu --example host_flow --locked
```

It is also declared as a test-enabled, harness-free example so
`cargo test --workspace` runs its assertions as part of the normal gate. Read it
as one end-to-end host loop in order:

1. **Prompt and channel setup** — `feishu_system_prompt` with tool descriptors,
   then `FeishuConfig` (`ToolCatalog`) and `FeishuChannel::new`.
2. **Streaming previews** — `open_streaming`, incremental `push_source` calls,
   quiet preview cards, `fallback_text()`, and a host-side debounce/delivery
   stub.
3. **Finish, queries, and resolution** — `finish_source` promotes to Ready and
   emits `HostEffect::ToolCall` queries; a fake tool runs and
   `Command::ResolveTool` resolves each request.
4. **Persistence and reopen** — the updated `MessageRecord` is stored in an
   in-memory map keyed by chat + message, and `open_ready(&record)` reopens a
   fresh session and reissues queries.
5. **Callbacks and mutations** — realistic button and form callback JSON is
   decoded with `decode_card_action`, filtered/coerced via `FormSpec`, applied
   with `apply_interaction`, and a resulting Mutation tool call is resolved for
   both success and failure with resumed events observed.
6. **Host events** — `HostEvent`s are formatted into host-facing text and
   assertions for `ContinueConversation`, `OpenUrl`, and `CustomAction`
   handling.
7. **Card gate** — every produced card passes `validate_feishu`; card delivery
   is a documented host-side stub, never a crate dependency.

## Adopting in cola

Use this checklist against cola's existing host seams. Every item is a host
responsibility; none requires a transport, timer, or store dependency inside
CrabUI.

- [ ] **Message store seam** — store serialized `MessageRecord { source, state }` keyed by chat id + message id; write the new record after every render, resolution, or interaction.
- [ ] **Live session map seam** — keep `FeishuSession` values in memory keyed by the same chat + message identity, with eviction and lazy `open_ready` reopening from the stored record.
- [ ] **Callback ingress and ack seam** — parse the callback with `decode_card_action` against the latest form specs, apply `apply_interaction` synchronously, persist the record, queue the card update, and acknowledge within the 3-second deadline; surface `CallbackError` and diagnostics through host-owned copy.
- [ ] **Preview scheduler seam** — feed model chunks into `push_source`, debounce card updates around 500 ms, skip unchanged cards, and call `finish_source` when the model reply ends.
- [ ] **Tool executor seam** — dispatch each `HostEffect::ToolCall` to the existing tool/MCP runner, then return outcomes through `Command::ResolveTool` and continue until effects drain.
- [ ] **Refresh timer seam** — register one host timer per `RefreshSchedule`, trigger `Command::Refresh` for its query on each tick, and replace or cancel timers by schedule generation or message lifecycle.
- [ ] **Model conversation formatter seam** — translate `HostEvent`s (`ContinueConversation`, `OpenUrl`, `CustomAction`) plus `form_name`/`form_state` into the host's assistant turn and side effects, and generate the system prompt with `feishu_system_prompt` using matching tool descriptors.
- [ ] **Feishu card client seam** — gate every card through `validate_feishu`, send or patch interactive cards through the host's existing client, and use `fallback_text()` for notification text.
- [ ] **Error copy seam** — map `RenderResult.diagnostics` codes to user-facing messages in the host; do not expect the channel to emit localized error cards.
