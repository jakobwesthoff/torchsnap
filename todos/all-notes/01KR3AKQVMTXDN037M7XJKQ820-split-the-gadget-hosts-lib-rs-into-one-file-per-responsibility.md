---
title: "Split the gadget host's lib.rs into one file per responsibility"
kind: refactor
component: gadget-host
status: needs-discussion
horizon: next
---
# Split the gadget host's lib.rs into one file per responsibility

`GadgetHost` in `crates/torchsnap-gadget-host/src/lib.rs` holds six conceptually independent responsibilities in one struct and one file. The decomposition has not started.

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

## Decided 2027-01-01

- The split comes directly after the new order of files in `crates/torchsnap-app`, and the cut is discussed before the work starts.
- It is a split by meaning and not by size. Each file holds one responsibility, and its name says which one.
- Somebody who searches for a thing looks once, in the obvious place. So a word has one meaning, and a folder is made only when several files together are one thing.
- Moves and changes of code are separate commits. No new types or traits only for the layout, and no architecture test that enforces it.

State on 2027-01-01: `lib.rs` has 2990 lines, of which the one `impl GadgetHost` block takes about 1720 (lines 845 to 2567). Before it stand the provisioning context, `build_slot`, the shortcut targets, `GadgetSlot` with its crash hook and the setting routes. After it stand the functions that turn slots off, and the prefix and search helpers. `src/tests.rs` has 3233 lines and covers all of it, so it is to be cut along the same lines.

To discuss first: whether the files of the proposal below are the right cut, and whether `GadgetHost` stays one type with several `impl` blocks or hands work to types of its own, as `ViewSessions` and `RefreshHub` already do.

## Already in place

Gadgets receive context through `ProvisioningContext` at provision
time, and `AppHandle` does not appear in the `Gadget` trait.

## Remaining work

The core decomposition has barely started. Some pieces of item 4 are out: `GadgetSlot::submit` owns each gadget's change queue,
`route_setting_key` and `deliver_setting_change` route a settings key to
its slot, and `GadgetStatusStore` lives in `crates/torchsnap-gadget-services/src/host_api/gadget_status.rs`.
These are free functions and a helper type, not the extraction below.

`crates/torchsnap-gadget-host/src/lib.rs` had 3 101 lines on 2026-12-05.
Further fields of the struct hold the gadgets' status (`GadgetStatusStore`, ADR 91)
and the search refresh (`RefreshHub` in `crates/torchsnap-gadget-host/src/search_refresh.rs`, driven by
`GadgetHost::refresh_run`); prefix routing gained an owner table
(`prefix_owners`). Refresh could become its
own type after the split.

## Proposal (2026-12-26)

Move code into files first and add no new manager types until the moves show a need for one. Read in the code, not tried. `lib.rs` had 3174 lines on 2026-12-26.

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
