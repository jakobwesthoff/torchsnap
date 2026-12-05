# Gadget Messaging and Settings Page Calls

## Overview

The calls a gadget's settings page makes for its `stats` and `action`
items run parallel to the search pipeline. A search query never
travels through them.

Settings pages are data (ADR 0077). A `stats` item asks the gadget for
rows by the item's `message` value, and an `action` item runs the
gadget's action of that `message` value. For a WASM gadget both go
through the `gadget-events` export; a native gadget answers them in its
own `Gadget::stats` and `Gadget::settings_action`.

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
    ├── native gadget   → its own stats / settings_action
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
- `refresh-search`, `report-problem` and `clear-problem` go to the host as the effects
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

A native gadget whose settings page has `stats` or `action` items
overrides `Gadget::stats` and `Gadget::settings_action`
(`crates/torchsnap-core/src/gadgets/mod.rs`); the clipboard gadget
answers `settings_stats` and `settings_clear_history` there. The
defaults answer every item with an error that names it: `the gadget has
no statistics "<item>"` and `the gadget has no action "<item>"`.

## No message channel

No gadget has a message channel. The `messaging` export left the WIT
with 0.8.0 (ADR 0122) and has no replacement, and native gadgets have
none either: settings page items take the path above, and a gadget's
own UI is a view (ADR 0124). The clipboard history, for one, reloads
its open sessions with `ViewHost::notify_all` when the history changes.

## Control Channel (out of scope)

The Unix-domain `control.sock` JSON-RPC server in
`crates/torchsnap-core/src/control/` is unrelated to gadget messaging.
It exists for external automation and answers every method through a
`ControlHost` that the embedding program implements
(`crates/torchsnap-core/src/control/host.rs`).
