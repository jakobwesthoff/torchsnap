# Gadget Messaging and Settings Page Calls

## Overview

Two channels run *parallel* to the search pipeline: the calls a
gadget's settings page makes for its `stats` and `action` items, and
the message channel of native gadgets. A search query never travels
through either.

Settings pages are data (ADR 0077). A `stats` item asks the gadget for
rows by the item's `message` value, and an `action` item runs the
gadget's action of that `message` value. For a WASM gadget both go
through the `gadget-events` export; a native gadget answers them through
`Gadget::handle_message`.

End-to-end shape of a settings page call:

```
settings window
    │   GadgetsPort::stats(id, item) / GadgetsPort::settings_action(id, item)
    ▼
crates/torchsnap-app/src/adapters/gadgets.rs
    │   torchsnap_core::runtime::spawn_blocking
    ▼
GadgetHost::stats(source, item) / GadgetHost::settings_action(source, item)
    │   match by gadget id (source)
    ▼
Gadget::stats(item) / Gadget::settings_action(item)
    │
    ├── native default  → handle_message(item, {"kind":"stats"} / {"kind":"action"})
    └── WasmGadgetBridge → gadget-events.stats(item) on the lane
                           / settings-action(item) event of gadget-events.update
```

The settings window gives the call 10 seconds (`MESSAGE_TIMEOUT` in
`crates/torchsnap-app/src/models/gadgets.rs`). After that the item
shows "The gadget did not answer in time". A failure reaches the page
as a `PortError` with the `anyhow` chain as its detail.

## Host routing

`GadgetHost::stats` and `GadgetHost::settings_action`
(`gadget_host.rs`) find the slot whose `gadget.id() == source`
(`find_dispatch_target`) and call the gadget.

`stats` answers `Vec<StatLine>`, rows of `label` and `value` text.
`settings_action` answers a `SettingsActionReply { message }`: `None`
when the action worked, the failure text otherwise. The page shows the
message as a red error under the item until the action runs again
(ADR 0119).

## WASM bridge

`WasmGadgetBridge::stats` (`crates/torchsnap-core/src/wasm/bridge.rs`)
runs `gadget-events.stats(item)` on the gadget's lane (`run_stats`)
under the call's time limit and maps each `stat-row` to a `StatLine`.

`WasmGadgetBridge::settings_action` sends the `settings-action(item)`
event alone in a `gadget-events.update` call (`run_alone`) and judges
the effects of the answer with `judge_settings_action`
(`wasm/judge.rs`):

- The text of the first `show-message` is the action's failure. A
  message that is empty or white space becomes "The settings action
  failed", since the page shows an error only when there is a text.
- `refresh-search` and `report-problem` go to the host as the effects
  of a call without a user stamp.
- `open-settings` does nothing: the user is in Settings already.
- Every other effect, a second message included, is dropped with a
  `gadget.effect` warn record per kind.

A call on a disabled gadget fails with `stats() called on disabled
gadget` or `settings_action() called on disabled gadget`, and the
bridge logs it through `log_dispatched_while_disabled`.

### WIT contract

```wit
// interface gadget-events
update: func(events: list<gadget-event>) -> result<gadget-update, string>;
stats: func(item: string) -> result<list<stat-row>, string>;

record stat-row {
  label: string,
  value: string,
}
```

An `err(string)` from `stats` shows as the item's error.

## Rust SDK

`gadgets/gadget-sdk/src/gadget.rs`: a gadget answers a `stats` item in
`Gadget::stats(&self, item) -> Result<StatsReply, String>` and an
`action` item in `Gadget::update` as `GadgetEvent::SettingsAction(item)`:

```rust
fn stats(&self, item: &str) -> Result<StatsReply, String> {
    match item {
        "settings_stats" => history_entry_count().map(settings_stats_reply),
        other => StatsReply::unknown_item(other),
    }
}

fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
    match event {
        GadgetEvent::SettingsAction(action) => match action.as_str() {
            "settings_clear_history" => match clear_history() {
                Ok(()) => Cmd::none(),
                Err(failure) => Cmd::show_message(failure),
            },
            other => Cmd::show_message(format!("unknown settings action: {other}")),
        },
        _ => Cmd::none(),
    }
}
```

`StatsReply` (`settings_page.rs`) collects rows with `.row(label,
value)`. The default `stats` answers every item with the error
`gadget has no statistics: <item>`, and `StatsReply::unknown_item(item)`
gives a gadget's own fall-through arm the same error. The SDK keeps one
message per settings action as well: of several, the first counts and
the others are dropped with a warn record, and a blank one becomes "The
settings action failed" (`one_failure` in `adapter.rs`).

`gadgets/calculator/src/lib.rs` has both: a statistics block fed by
`settings_stats` and the "Clear history" action
`settings_clear_history`.

## Native gadgets

`Gadget::handle_message` in `crates/torchsnap-core/src/gadgets/mod.rs`:

```rust
fn handle_message(
    &self,
    _method: &str,
    _payload: serde_json::Value,
    _sink: std::sync::Arc<dyn crate::sinks::MessageSink>,
) -> anyhow::Result<serde_json::Value> {
    anyhow::bail!("gadget does not handle custom messages")
}
```

The default rejects everything; gadgets opt in by overriding. The
`sink` (`MessageSink`, `crates/torchsnap-core/src/sinks.rs`) allows
pushing streamed updates; a send fails with `SinkClosed` once the
receiving side is gone.

The defaults of `Gadget::stats` and `Gadget::settings_action` call
`handle_message` with the item's `message` value as the method, a sink
that refuses every send, and the payload `{"kind":"stats"}` or
`{"kind":"action"}`. A native gadget answers `{"rows": [...]}` for
stats, and `{}`, `null` or `{"message": "..."}` for an action.

### Long-lived subscriptions (native only)

The native clipboard gadget keeps the sink of its `"search"` message as
`ActiveQuery` (`crates/torchsnap-core/src/gadgets/clipboard/storage.rs`).
When clipboard contents change, the gadget re-runs the stored query and
pushes results through the stored sink, so one sink covers a session of
result updates. This pattern depends on holding a `MessageSink` across
async events and is therefore not available to WASM gadgets.

## The WASM `messaging` export

<!-- docs-rewrite: changes with R6 -->
The WIT still has `messaging.handle-message(method, payload) ->
result<string, string>`, and `WasmGadgetBridge::handle_message`
forwards to it with JSON strings on both sides. The app calls neither
`GadgetHost::handle_message` nor a WASM gadget's `messaging` export:
settings page items take the path above. The Rust SDK keeps the
`Messaging` trait and `impl_noop_messaging!` for gadgets written before
`Gadget`, and a hidden `Gadget::handle_message` that answers the
export for a `Gadget` (the calculator answers `copy` there for its
former launcher views). A later step removes the export and these
types.

## Control Channel (out of scope)

The Unix-domain `control.sock` JSON-RPC server in
`crates/torchsnap-core/src/control/` is unrelated to gadget messaging.
It exists for external automation and answers every method through a
`ControlHost` that the embedding program implements
(`crates/torchsnap-core/src/control/host.rs`).
