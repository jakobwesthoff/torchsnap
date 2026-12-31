---
title: "Pin clipboard history entries"
kind: feature
component: gadgets
---
# Pin clipboard history entries

Users should be able to pin clipboard history entries so they stay at the top of the history regardless of age. Pinned entries are not subject to the retention policy (30 days by default, the `retention_days` setting). The pin action and the pinned section live in the clipboard history view, which is a view of the clipboard gadget in the launcher.

## Scope

- Pin and unpin action on clipboard entries, from the history view's action slots or a keyboard shortcut.
- Pinned entries shown in their own section at the top of the history list (the ui kit has `Section`, `gadgets/ui-kit/src/primitives.rs`).
- Pinned entries survive the retention cleanup.
- Pin state stored with the entry.

## Where

All in `gadgets/app-torchsnap-clipboard-manager/`:

- Schema: a second migration beside `migrations/001_init.sql` adding a pinned flag (or pin time, for an order among pins) to `clipboard_entries`.
- `src/history.rs`: `delete_oldest` skips pinned rows, which covers the storage time and "Clear history" (both through `delete_part`) and the entries that make room in a full database (`insert`). `matching_seqs` (`src/index.rs`) orders by `seq` alone, so pinned rows come first only through a query of their own.
- `src/view.rs` adds the action and the section.

Open questions: whether the settings page's "Clear history" action (`request_clear`) removes pinned entries too, which then takes a path of its own past the skip in `delete_oldest`, and whether a pinned entry makes room when the database is full and nothing else is left.
