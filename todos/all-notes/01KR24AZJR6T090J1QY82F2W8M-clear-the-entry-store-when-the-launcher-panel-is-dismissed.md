---
title: "Clear the entry store when the launcher panel is dismissed"
kind: improvement
component: gadget-host
---
# Clear the entry store when the launcher panel is dismissed

The host's entry store keeps the last search session's entries after the launcher is dismissed, until the next search clears them. The residue is bounded and cannot be executed while the launcher is hidden, so clearing it on dismiss is only worth doing if profiling shows meaningful memory use.

## Context

The GPUI launcher (`crates/torchsnap-app/src/windows/launcher/session.rs`)
clears its query on dismiss, then fades the window out and closes it
(`fade::close_faded`). `revive()` in `window.rs` empties a launcher that
is shown again while it fades. The launcher's own result list therefore
does not survive a dismiss.

What remains is in the core host. `EntryStore`
(`crates/torchsnap-host-api/src/entry_store.rs`) holds the most recent search
session's `ScoredEntry` values in a host-side map, so `execute()` can
pass the full entry back to the gadget. After ADR 0006 it serves the same
purpose for the per-slot commands: the host takes the chosen slot's
command from the stored entry. `GadgetHost` owns it in the `entry_store`
field (`crates/torchsnap-gadget-host/src/lib.rs`) and clears it only at
the start of each search (`entry_store.begin_search`).

When the launcher is dismissed without a new search, the entries stay in
memory until the next search starts. Still so on R3's branch
`rw-r3async` (2026-11-20). Step U3 of the gadget rebuild puts the inline
view into the entry store as well (U3 todo, "The entry store resolves the
inline's six slots"), which makes the residue larger.

This is bounded: at most one search session's worth of entries
(typically a few hundred small structs). The stale entries cannot be
executed because the launcher is gone.

## Proposed change

Clear the `EntryStore` from the host when the launcher is dismissed. This
needs a host call that the dismiss path in `session.rs` (`dismiss`)
makes. A plain hide does not clear it, as a hide keeps the query and so
the results the entries belong to. The old Tauri command `search_reset`
no longer exists, so there is nothing to revive.

Only worth implementing if profiling shows the retained entries consume
meaningful memory, e.g. gadgets attaching large command payloads to their
actions.

## Related

- ADR 0006 (`docs/adr/0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md`):
  per-slot commands on each entry's actions, stored in the entry
  store.
