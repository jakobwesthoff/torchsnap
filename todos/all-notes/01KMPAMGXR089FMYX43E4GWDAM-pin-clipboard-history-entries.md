---
title: "Pin clipboard history entries"
kind: feature
component: gadgets
---
# Pin clipboard history entries

Users should be able to pin clipboard history entries so they stay at the top of the history regardless of age. Pinned entries are not subject to the retention policy (30 days by default, the `retentionDays` setting). The pin action and the pinned section live in the clipboard history view, which is a launcher view in the GPUI rewrite.

## Scope

- Pin and unpin action on clipboard entries, from the history view's action slots or a keyboard shortcut.
- Pinned entries shown in their own section at the top of the history list (sections in a view's rows list come with U4).
- Pinned entries survive the retention cleanup.
- Pin state stored with the entry.

## Where

All in `crates/torchsnap-core/src/gadgets/clipboard/` (base `93d8336a`, 2026-11-20):

- Schema: a migration after `MIGRATION_001` in `schema.rs` adding a pinned flag (or pin time, for an order among pins) to `clipboard_entries`.
- `storage.rs`: `delete_expired_entries` skips pinned rows; `search_history` orders pinned rows first, or returns them apart for the section; `stats` may count them.
- The clipboard history view adds the action and the section.

Open question: whether the settings page's "Clear history" action (`settings_clear_history`, `clear_all` in `storage.rs`) removes pinned entries too.
