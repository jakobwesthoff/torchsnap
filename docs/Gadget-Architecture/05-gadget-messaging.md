# Gadget Messaging and Settings Page Calls

## Overview

The calls a gadget's settings page makes for its `stats` and `action`
items run parallel to the search pipeline. A search query never
travels through them.

Settings pages are data (ADR 0015). A `stats` item asks the gadget for
rows by the item's `id`, and an `action` item runs the gadget's action of
that `id`. For a WASM gadget both go
through the `gadget-events` export; a native gadget answers them in its
own `Gadget::stats` and `Gadget::settings_action`.

End-to-end shape of a settings page call:

```
settings window
    │   GadgetsPort::stats(id, item) / GadgetsPort::settings_action(id, item)
    ▼
crates/torchsnap-app/src/adapters/gadgets.rs
    │   torchsnap_base::runtime::spawn_blocking
    ▼
GadgetHost::stats(source, item) / GadgetHost::settings_action(source, item)
    │   match by gadget id (source); stats checks the tree it gets back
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
(`crates/torchsnap-gadget-host/src/lib.rs`) find the slot whose `gadget.id() == source`
(`find_dispatch_target`) and call the gadget.

`stats` answers the gadget's tree, checked by
`Primitive::from_wire(&tree, Root::Stats, &Caps::HOST)` as a display-only
tree of primitives. A tree the host refuses is the error of the item.
`settings_action` answers a `SettingsActionReply { message, notice }`.
`message` is `None` when the action worked, the failure text otherwise;
the page shows it as a red error under the item until the action runs
again (ADR 0044). `notice` is what an action that worked found or did,
which the page shows under the item for a few seconds (ADR 0015); a `message` beside
it wins (`outcome_of_settings_action` in
`crates/torchsnap-app/src/windows/settings/sources/gadget.rs`). Only
native gadgets set `notice`, such as the App Launcher's "Found 214
applications" after a rescan; the WASM bridge answers with `message`
alone.

## WASM bridge

`WasmGadgetBridge::stats` (`crates/torchsnap-gadget-runtime/src/bridge.rs`)
runs `gadget-events.stats(stats-request)` on the gadget's lane
(`run_stats`) under the call's time limit and hands the tree to `GadgetHost::stats`
as the gadget wrote it. The host does the checking, as it does for a
native gadget's tree.

`WasmGadgetBridge::settings_action` sends the `settings-action(id)`
event alone in a `gadget-events.update` call (`run_alone`) and judges
the effects of the answer with `judge_settings_action`
(`judge.rs`):

- The text of the first `show-message` is the action's failure. A
  message that is empty or white space becomes "The settings action
  failed", since the page shows an error only when there is a text.
- `rerun-query`, `report-problem` and `clear-problem` go to the host as the effects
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
update: func(request: update-request) -> result<gadget-update, string>;
stats: func(request: stats-request) -> result<tree, string>;

record stats-request {
  item: string,            // the `id` of the settings page item
}
```

An `err(string)` from `stats` shows as the item's error.

## Rust SDK

`gadgets/gadget-sdk/src/gadget.rs`: a gadget answers a `stats` item in
`Gadget::stats(&self, &StatsRequest) -> Result<StatsReply, String>` (the
`item` field of the request is the item's `id`) and an `action` item in
`Gadget::update` as `GadgetEvent::SettingsAction(id)`:

```rust
fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
    match request.item.as_str() {
        "stats" => history_entry_count().map(settings_stats_reply),
        other => StatsReply::unknown_item(other),
    }
}

fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
    match event {
        GadgetEvent::SettingsAction(action) => match action.as_str() {
            "clear-history" => match clear_history() {
                Ok(()) => Cmd::none(),
                Err(failure) => Cmd::show_message(failure),
            },
            other => Cmd::show_message(format!("unknown settings action: {other}")),
        },
        _ => Cmd::none(),
    }
}
```

`StatsReply` (`gadgets/gadget-sdk/src/settings_page.rs`) collects rows
with `.row(label, value)`. `StatsReply::into_tree` sends them as the
kit's `facts` in the rows layout, one fact a row, each label and value
cleaned and cut to a line. The default `stats` answers every item with the error
`gadget has no statistics: <item>`, and `StatsReply::unknown_item(item)`
gives a gadget's own fall-through arm the same error. The SDK keeps one
message per settings action as well: of several, the first counts and
the others are dropped with a warn record, and a blank one becomes "The
settings action failed" (`one_failure` in `adapter.rs`).

`gadgets/app-torchsnap-calculator/src/lib.rs` has both: a statistics block with the
id `stats` and the "Clear history" action with the id `clear-history`.

## Native gadgets

A native gadget whose settings page has `stats` or `action` items
overrides `Gadget::stats`, which answers a `TreeJson`, and
`Gadget::settings_action`
(`crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`); the clipboard gadget
answers `stats` and `clear-history` there. The
defaults answer every item with an error that names it: `the gadget has
no statistics "<item>"` and `the gadget has no action "<item>"`.

## No message channel

No gadget has a message channel: settings page items take the path
above, and a gadget's
own UI is a view (ADR 0005). The clipboard history, for one, reloads
its open sessions with `ViewHost::notify_all` when the history changes.

## Control Channel (out of scope)

The Unix-domain `control.sock` JSON-RPC server in
`crates/torchsnap-control/src/` is unrelated to gadget messaging.
It exists for external automation and answers every method through a
`ControlHost` that the embedding program implements
(`crates/torchsnap-control/src/host.rs`).
