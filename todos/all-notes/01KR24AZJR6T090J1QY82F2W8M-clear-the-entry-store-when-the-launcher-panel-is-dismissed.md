---
title: "Clear the entry store when the launcher panel is dismissed"
kind: improvement
component: gadget-host
---
# Clear the entry store when the launcher panel is dismissed

The host's entry store keeps the last search session's entries after the launcher is dismissed, until the next search clears them. The residue is bounded and cannot be executed while the launcher is hidden, so clearing it on dismiss is only worth doing if profiling shows meaningful memory use.

## Context

The GPUI launcher (`crates/torchsnap-app/src/windows/launcher/lifecycle.rs`)
clears its query on dismiss, then fades the window out and closes it
(`fade::close_faded`). The launcher's own result list therefore does
not survive a dismiss.

What remains is in the core host. `CurrentSearch`
(`crates/torchsnap-gadget-host/src/search/current_search.rs`) holds what belongs to
the search on screen. Its `EntryStore` (`search/entry_store.rs`) keeps the
rows, one `Hits` per source, so the host can turn the chosen row's slot into
its command (ADR 0006), and beside it stands the winning inline view
(`search/inline_view.rs`). `CurrentSearch::begin` replaces all of it at the
start of the next search.

When the launcher is dismissed without a new search, the entries stay in
memory until the next search starts, as ending a search
(`CurrentSearch::end`) only drops its sink. Read in the code on 2027-01-01.
The inline view makes the residue larger.

This is bounded by one search: the rows the gadgets answered and the hits
of the catalog match. Those hits share the published catalogs, so a catalog
that its gadget has since replaced, of up to 20,000 entries, stays in memory
until the next search. The stale entries cannot be executed because the
launcher is gone.

## Proposed change

Have the host forget the rows and the inline view when the launcher is
dismissed. This
needs a host call that the dismiss path in `lifecycle.rs` (`dismiss`)
makes. A plain hide does not clear it, as a hide keeps the query and so
the results the entries belong to.

Only worth implementing if profiling shows the retained entries consume
meaningful memory, such as large command payloads or a replaced catalog.

## Related

- ADR 0006 (`docs/adr/0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md`):
  per-slot commands on each entry's actions, stored in the entry
  store.
