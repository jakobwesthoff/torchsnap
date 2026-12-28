---
title: "Unify the two reactive settings-change systems"
kind: refactor
component: backend
status: needs-discussion
---
# Unify the two reactive settings-change systems

Settings changes reach subscribers through two separate reactive systems with different semantics, and one dispatch thread routes between them. A single settings-change bus would remove the duplicated mechanism and the routing branch that grows with each new consumer.

## Problem

Settings changes flow through two separate reactive pathways, both fed by one dispatch thread (`spawn_settings_dispatch` in `crates/torchsnap-gadget-host/src/settings_dispatch.rs`):

1. **`SettingsNotifier` + `SettingsWatch<T>`**: tokio `watch`
   channels for non-gadget subsystems (FrecencyStore,
   ControlSocket, WebsiteMetadataService). Coalescing is inherent
   in `watch` semantics (latest value wins).

2. **`CoalescingDispatcher`**: per-gadget queue behind one mutex
   for gadget `setting_changed()` callbacks. The caller that finds no drain
   running drains the queue, one handler per slot (ADR 0013 fixed the lost
   wakeup there). Has its own dedup
   logic (same key = latest value; different keys = preserve
   chronological ordering).

The dispatch thread routes to both, and also to the shortcut reactor (`notify_shortcut_change`), each stage guarded on its own against panics:

```rust
notifier.notify(key, value.clone());      // path 1
host.handle_setting_changed(key, value);  // path 2
```

## Why this is bad

- Two systems solving the same problem (reactive propagation of
  settings changes with coalescing) using incompatible abstractions.
- The routing logic lives outside both systems in `settings_dispatch.rs`, growing
  a new branch for each new consumer type.
- A new subsystem author must choose between two systems with
  different trade-offs and no clear guidance.
- `CoalescingDispatcher` exists partly because `SettingsNotifier`
  wasn't designed for the gadget lifecycle's synchronous
  `setting_changed()` callback, a design gap, not a fundamental
  constraint.

## What step R3 adds

Each gadget slot's `CoalescingDispatcher<SlotChange>` carries three
kinds of change (`SlotChange` in `crates/torchsnap-gadget-host/src/lib.rs`):
the first `Start`, the host-managed `enabled.<id>` switch and the
gadget's own `Setting(key)`. With R3 a WASM gadget's
`setting_changed` no longer calls the guest: `WasmGadgetBridge`
(`crates/torchsnap-gadget-runtime/src/bridge/mod.rs`) queues a
`setting` event on the gadget's lane, and the lane coalesces again per
key, keeping the newest value
(`crates/torchsnap-gadget-runtime/src/runtime/lane.rs`, test
`setting_changes_coalesce_per_key_keeping_the_newest_value`). For WASM
gadgets a setting change therefore passes two coalescing layers. Native
gadgets still take the change from the dispatcher directly.

A unified bus has to keep what the dispatcher does beyond coalescing:
it orders the `Enabled` switch against the gadget's own settings and
serializes start and disable per slot (ADR 0013). The lane only exists
while a WASM gadget runs.

## Target shape

Unify on a single settings-change bus. Which one is open, on purpose:

- Extend `SettingsNotifier`, as sketched here.
- Remove `SettingsNotifier` and build typed watches on the settings
  store's own change stream. The todo `01M8MK2HFYDRXGMGCKRJEH4ZQ1` ("Watch
  a host setting through the store's change stream and its typed key
  instead of the SettingsNotifier") proposes that.

The two exclude each other. 2026-12-26, Jakob: undecided; a comparison of
both with code comes first, then the decision.

The first approach: extend
`SettingsNotifier` with a synchronous subscriber variant that handles
the coalescing semantics `CoalescingDispatcher` provides. Gadgets
subscribe the same way as FrecencyStore. The routing logic in
`settings_dispatch.rs` reduces to `notifier.notify()`. `CoalescingDispatcher`
becomes unnecessary.

## Affected files

- `crates/torchsnap-base/src/settings/notifier.rs`
- `crates/torchsnap-base/src/settings/coalescing_dispatcher.rs`
- `crates/torchsnap-gadget-host/src/settings_dispatch.rs` (the routing)
- `crates/torchsnap-gadget-host/src/lib.rs` (`GadgetHost::handle_setting_changed`, the settings dispatch path)
