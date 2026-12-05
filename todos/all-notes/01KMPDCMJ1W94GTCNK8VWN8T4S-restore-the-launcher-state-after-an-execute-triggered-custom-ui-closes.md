---
title: "Restore the launcher state after an execute-triggered custom UI closes"
kind: feature
component: ui
status: blocked
---
# Restore the launcher state after an execute-triggered custom UI closes

When a result's action opens a gadget view (the `open-view` effect, which replaced `PostAction::ShowCustomUI`), the launcher should keep its state (query, results, selected row) as the level below the view. When the user presses Escape on an empty query, or the view closes itself, that state comes back, so the user returns to exactly where they were.

## Current behavior

The GPUI launcher shows no gadget views: `convert_effects` in `crates/torchsnap-app/src/adapters/launcher.rs` turns `Effect::OpenView` into `PostAction::ViewUnavailable`, and the footer says the view is not available yet (ADR 0078). Nothing is kept or restored.

## Where the work happens

Step U4 of the gadget rebuild builds it, in the todo it depends on: the view stack of at most 4 levels with its return point (architecture `plans/gadget-ui2/architecture.md` in the GPUI rewrite logbook, section 3.3 and the Escape table of 9.9, decision Q39). The action path there: the launcher keeps the result list with its query as the stack's first level, clears the field and opens the session; Escape on an empty query closes the view and restores the result list and its query. A view opened by a shortcut dismisses instead, and a view with a prefix is treated as typed and keeps no return point. Close this todo with U4.

## What to check when U4 lands

- The architecture names the result list and its query. The selected row has to come back too: the row the action ran on is selected after Escape, not the first row. If U4 rebuilds the list by searching again, the selection is kept by the entry's key, as the launcher keeps it across result batches today (`keep_entry_after_merge` in `crates/torchsnap-app/src/windows/launcher/results.rs`).
- A test: run an action that opens a view from the third row of a query, press Escape, and find the query, the rows and the third row selected.

## Relations

- Depends on: [Add launcher views with lists driven by gadget sessions](01M7V7QKZ85R1RE17W56QA63AQ-add-launcher-views-with-lists-driven-by-gadget-sessions.md)
