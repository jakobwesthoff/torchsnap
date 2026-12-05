---
title: "Restore the launcher state after an execute-triggered custom UI closes"
kind: feature
component: ui
status: blocked
---
# Restore the launcher state after an execute-triggered custom UI closes

When a catalog-mode gadget entry's `execute()` returns `PostAction::ShowCustomUI`, the launcher should snapshot its current state (query, results, selected index) before showing the gadget's custom view. When the user presses Escape or `goBack()`, the snapshot is restored so the user returns to exactly where they were.

## Current behavior

The GPUI launcher shows no custom views: `ShowCustomUI` becomes `PostAction::ViewUnavailable` (`crates/torchsnap-app/src/adapters/launcher.rs`) and the footer says the view is not available yet (ADR 0078). Nothing is snapshot or restored. Without a snapshot, Escape from an execute-triggered custom UI would return to an empty query state. That is acceptable for the clipboard manager, whose entry is always findable, but loses context for drill-in flows where the user was mid-search.

## Future implementation

- On entering a custom view: keep the query, the results and the selected index in the launcher view (`crates/torchsnap-app/src/windows/launcher/mod.rs`).
- On leaving it: restore from the snapshot instead of clearing the query.
- Stack-based if nested drill-ins are ever needed (unlikely near-term).

## Dependencies

- Related to ADR 0013 topic 1 (execute-triggered activation path); ADR 0078 supersedes ADR 0013.

## Relations

- Depends on: [Decide how gadgets provide UI without a WebView](01M7G96Y9FAEZ0CXSZ261GQ37P-decide-how-gadgets-provide-ui-without-a-webview.md)
