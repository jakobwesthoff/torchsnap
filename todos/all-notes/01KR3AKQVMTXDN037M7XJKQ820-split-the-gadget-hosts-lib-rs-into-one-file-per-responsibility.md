---
title: "Split the gadget host's lib.rs into one file per responsibility"
kind: refactor
component: gadget-host
---
# Split the gadget host's lib.rs into one file per responsibility

`GadgetHost` in `crates/torchsnap-gadget-host/src/lib.rs` holds six conceptually independent responsibilities in one struct and one file. The capability refactor removed the AppHandle/GadgetContext FIXME from `enable()`, but the decomposition itself has not started.

## Problem

`GadgetHost` owns six conceptually independent responsibilities
behind a single struct:

1. **Gadget registry**: `slots: Vec<GadgetSlot>`, registration,
   source-kind mapping.
2. **Search routing**: prefix matching, catalog matching
   (`search_catalogs_static`), concurrent query dispatch, result merging.
3. **Shortcut management**: global shortcut registration, reactive
   re-registration, `watched_keys` set.
4. **Settings-change dispatch**: routing `enabled.<id>` and
   `gadgets.<id>.*` changes, driving enable/disable transitions.
5. **Entry store correlation**: keeping the shown results so
   `execute()` can resolve the action of a stored entry and record its
   use (`resolve_and_record_use`).
6. **Capability provisioning**: `ProvisioningContext` and `build_provisioned_caps` (about 175 lines).

Further facts for the split:

- View sessions (noted 2026-12-26): `GadgetHost` has eight public view methods (`open_view`, `send_view`, `activate_view`, `report_view_painted`, `want_view_excerpt`, `open_view_link`, `dismiss_view_overlay`, `close_view`). Six of them are `self.sessions_of(gadget)?.<call>(..)` with a doc comment that repeats the one on `ViewSessions`; only `open_view` (checks that the gadget runs and has the view) and `activate_view` (records frecency) add something. Whichever part of the split owns the slots can offer `view_sessions(gadget)` and keep the two that do work. Before handing out the lane, check that a caller holding it across a turn-off and turn-on of the gadget does no harm: today every call looks the gadget up again.
- `GadgetHost::new` takes the store, the frecency store and the services (ADR 90). The larger form, `new(ctx, console)` in place of `new`, `set_console` and the context handed to every registration, belongs to this split.

## Partially addressed

The capability refactor resolved the FIXME about AppHandle/
GadgetContext on `enable()`: gadgets now receive context through
`ProvisioningContext` at provision time, and `GadgetContext` is
removed. `AppHandle` no longer appears in the `Gadget` trait.

## Remaining work

The core decomposition has barely started. Some pieces of item 4 moved
since: `GadgetSlot::submit` owns each gadget's change queue,
`route_setting_key` and `deliver_setting_change` route a settings key to
its slot, and `GadgetStatusStore` lives in `crates/torchsnap-gadget-services/src/host_api/gadget_status.rs`.
These are free functions and a helper type, not the extraction below.

Step R3 of the GPUI rewrite (2026-11-20) grew the
struct further: `gadget_host.rs` went from about 5 300 to 6 900 lines (it is now `crates/torchsnap-gadget-host/src/lib.rs`, 3 101 lines on 2026-12-05, after the crate split).
New fields hold the gadgets' status (`GadgetStatusStore`, ADR 91)
and the search refresh (`RefreshHub` in `crates/torchsnap-gadget-host/src/search_refresh.rs`, driven by
`GadgetHost::refresh_run`); prefix routing gained an owner table
(`prefix_owners`). Refresh could become its
own type after the split.

## Proposal (cleanup review of 2026-12-26)

Two reviewers looked at this independently, and both advise to move code into files first and to add no new manager types until the moves show a need for one. Read in the code, not tried. `lib.rs` had 3174 lines on that day.

Each file gets its part and, where needed, its own `impl GadgetHost` block. In this order:

1. `provisioning.rs`: `ProvisioningContext`, `build_provisioned_caps` (a method of `GadgetHost`). The handwritten `Clone` of `ProvisioningContext` can be derived.
2. `slot.rs`: `GadgetSlot`, `build_slot`, `SlotLinks`, `SlotChange`, `route_setting_key`, `crash_hook`. Every other part uses the slot, so it comes before them. `build_slot` moves `status`, `shortcut_signal`, `bundled_dev_ids` and `refresh` of `SlotLinks` into fields of `GadgetSlot` of the same names.
3. `effects.rs`: done, as `EffectHandler`.
4. `shortcuts.rs` (exists, with `plan_shortcuts` and the shortcut problem state): `register_all_shortcuts` and what belongs to it.
5. `search.rs` with `InlineState` and the catalog search, and `routing.rs` with the prefix functions.
6. `views.rs`, `actions.rs` and `quit.rs`.

`settings_dispatch.rs`, `lifecycle.rs` and `shortcuts.rs` exist already. The functions in `lifecycle.rs` take four to six loose references that all come from one slot; once `slot.rs` exists they can take the slot.

Watch out for `start_with` in `lifecycle.rs`: it stores `running` before it reads `active`. That order lets a switch that goes off during a start be seen and must stay.

Done when `lib.rs` holds the struct, its construction and registration.

## Affected files

- `crates/torchsnap-gadget-host/src/lib.rs`
- `crates/torchsnap-gadget-host/src/settings_dispatch.rs` (`spawn_settings_dispatch`, the settings-changed dispatch) and `crates/torchsnap-app/src/adapters/core.rs` (initialization)
