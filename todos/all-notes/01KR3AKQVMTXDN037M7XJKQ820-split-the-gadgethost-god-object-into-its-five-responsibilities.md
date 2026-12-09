---
title: "Split the GadgetHost god object into its five responsibilities"
kind: refactor
component: gadget-host
---
# Split the GadgetHost god object into its five responsibilities

`GadgetHost` in `crates/torchsnap-gadget-host/src/lib.rs` holds five conceptually independent responsibilities in one struct. The capability refactor removed the AppHandle/GadgetContext FIXME from `enable()`, but the decomposition itself has not started.

## Problem

`GadgetHost` owns five conceptually independent responsibilities
behind a single struct:

1. **Gadget registry**: `slots: Vec<GadgetSlot>`, registration,
   source-kind mapping.
2. **Search routing**: prefix matching, catalog fuzzy matching with
   nucleo, concurrent query dispatch, result merging.
3. **Shortcut management**: global shortcut registration, reactive
   re-registration, `watched_keys` set.
4. **Settings-change dispatch**: routing `enabled.<id>` and
   `gadgets.<id>.*` changes, driving enable/disable transitions.
5. **Entry store correlation**: keeping the shown results so
   `execute()` can resolve the action of a stored entry and record its
   use (`resolve_and_record_use`).

## Partially addressed

The capability refactor resolved the FIXME about AppHandle/
GadgetContext on `enable()`: gadgets now receive context through
`ProvisioningContext` at provision time, and `GadgetContext` is
removed. `AppHandle` no longer appears in the `Gadget` trait.

## Remaining work

The core decomposition has barely started. Some pieces of item 4 moved
since: `GadgetSlot::submit` owns each gadget's change queue,
`route_setting_key` and `deliver_setting_change` route a settings key to
its slot, and `EnableFailures` lives in `crates/torchsnap-gadget-services/src/host_api/gadget_status.rs`.
These are free functions and a helper type, not the extraction below.

Step R3 of the GPUI rewrite (branch `rw-r3async`, 2026-11-20) grew the
struct further: `gadget_host.rs` went from about 5 300 to 6 900 lines (it is now `crates/torchsnap-gadget-host/src/lib.rs`, 3 101 lines on 2026-12-05, after the crate split).
New fields hold crash and problem notes and the status announcer
(`CrashNotes`, `ProblemNotes`, `StatusAnnouncer` in `crates/torchsnap-gadget-services/src/host_api/gadget_status.rs`)
and the search refresh (`RefreshHub` in `crates/torchsnap-gadget-host/src/search_refresh.rs`, driven by
`GadgetHost::refresh_run`); prefix routing gained an owner table
(`prefix_owners`). Status reporting and refresh are candidates for their
own types in the same split.
- Extract `ShortcutManager`, `SearchRouter`, and
  `SettingsDispatcher` as distinct types.
- `GadgetHost` becomes a thin coordinator that owns the slot
  registry and delegates.
- The shortcut system gets its own lifecycle
  (`shortcut_signal_rx: Mutex<Option<Receiver>>` pattern).
- Search routing and shortcut management share no state except
  `self.slots` and `self.store`, but are forced into the same
  struct.

## Affected files

- `crates/torchsnap-gadget-host/src/lib.rs`
- `crates/torchsnap-gadget-host/src/settings_dispatch.rs` (`spawn_settings_dispatch`, the settings-changed dispatch) and `crates/torchsnap-app/src/adapters/core.rs` (initialization)
