---
title: "Decide whether each gadget gets its own config file"
kind: investigation
component: backend
status: needs-discussion
tags: [config]
---
# Decide whether each gadget gets its own config file

Gadget settings live in the app's one `settings.json` under `gadgets.<id>.*` keys. This todo asks whether each gadget should instead get its own config file within its `gadget-home/<id>/` directory. Only the user can settle that direction.

## Today (checked 2026-11-20)

- `GadgetSettings` (`crates/torchsnap-base/src/settings/gadget_settings.rs`) gives a gadget its namespace by the prefix `gadgets.<id>.`; the WIT `settings` interface reads through it.
- Uninstall removes the gadget's keys with `strip_gadget_settings` (`crates/torchsnap-install/src/store.rs`), which takes the `enabled.<id>` key and every key under `gadgets.<id>.`. The prefix trap of a shorter id is covered: the test `keeps_the_keys_of_gadgets_whose_id_extends_the_stripped_one` strips `calc` and keeps `calculator`'s keys.
- The Settings window reads and writes the one store through `SettingsPort::write` (`crates/torchsnap-app/src/ports/settings.rs`), and the store's change events reach the gadget through the slot's `CoalescingDispatcher` (`GadgetHost::queue_setting_change`, `crates/torchsnap-gadget-host/src/settings_dispatch.rs`). Since ADR 0044 a WASM gadget receives a change as a `setting` event of `gadget-events.update`, queued on its lane.

## Potential benefits

- Cleanup on uninstall becomes deleting `gadget-home/<id>/`: database, config and cache go together, with no key scan of the shared store.
- Namespace scoping by file instead of by key prefix.

## Open questions

- The Settings window reads from one store. Per-gadget files need a store that aggregates or proxies them.
- Change events come from the shared store. A per-gadget file needs its own write-through or file watch to produce them.
- Migration of existing installs whose settings are in `settings.json`.
- Whether an export of the whole configuration (see Relations) gets simpler or harder.

## Relations

- Relates to: [Export and import the whole torchsnap configuration](01KMH1WKMSRENPK98DBKHCQ3CB-export-and-import-the-whole-torchsnap-configuration.md), which has to collect the gadget settings wherever they live
