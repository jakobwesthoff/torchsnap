---
title: "Show the five most used items per gadget with readable names in frecency stats"
kind: feature
component: backend
---

# Show the five most used items per gadget with readable names in frecency stats

The Frecency page of Settings shows totals only: events, unique items, events per gadget and the oldest event. This todo adds the five most used items per gadget, shown by their titles. The frecency store keeps only item IDs, so the titles have to be recorded alongside them.

## Today (checked 2026-12-26)

- `FrecencyStore::record(&EntryRef)` in `crates/torchsnap-gadget-services/src/host_api/frecency/store.rs` (an `EntryRef` names the gadget and the item) writes one row per use into `frecency_events`; no title is stored.
- The host records the use in `resolve_and_record_use` in `crates/torchsnap-gadget-host/src/actions.rs`, right before it runs the action. The rows come from the search's `EntryStore` (`crates/torchsnap-gadget-host/src/search/entry_store.rs`, held by `CurrentSearch`), which holds the `Hits` of each source, titles included. `EntryStore::command` returns the command of a slot only, so the title needs a second lookup with `Hits::find` and `Hits::row` (`crates/torchsnap-gadget-services/src/host_api/commands/types.rs`).
- Items of gadget views are recorded on a second path. `GadgetHost::activate_view` (the same file) records an item's action under the key `view:<view>:<key>` (`view_frecency_key`) for a view with `record_frecency`. These items are not in the `EntryStore`, and `Activated` (`crates/torchsnap-gadget-services/src/host_api/views/mod.rs`) carries the item's key but no title.
- Gadgets cannot record frecency themselves: the WIT `frecency` interface is read-only (`is-enabled`, `top-items`).
- `FrecencyStore::stats` returns `FrecencyStats` (totals, events per gadget, oldest event); `MaintenanceModel` in `crates/torchsnap-app/src/models/maintenance.rs` (`frecency_stats`, `frecency_lines` over a `FrecencyUsage`) turns it into the lines of the page's `Item::Stats` (`frecency()` in `crates/torchsnap-app/src/windows/settings/pages/host_pages.rs`).

## Proposal

Add a `frecency_items` lookup table in a new migration of `crates/torchsnap-gadget-services/src/host_api/frecency/schema.rs`:

```sql
CREATE TABLE frecency_items (
    gadget_id    TEXT NOT NULL,
    item_id      TEXT NOT NULL,
    display_text TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (gadget_id, item_id)
) WITHOUT ROWID;
```

`record` takes the title as a second parameter and upserts it, so the text stays current. `resolve_and_record_use` passes the row's `title`. For a view item the title has to come from the view session, for example as a further field of `Activated`. `stats` joins against `frecency_items` and returns the top five per gadget; the maintenance adapter adds them to the stats lines. The startup sweep that deletes events older than 90 days (`sweep_old_events`) also deletes item rows no event references any more, and "Clear history" clears both tables.
