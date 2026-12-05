---
title: "Give the selected item's detail to VoiceOver through the active option"
kind: improvement
component: ui
status: blocked
origin: discussion
tags: [gpui-rewrite, accessibility]
---
# Give the selected item's detail to VoiceOver through the active option

Deferred while planning step U5 of the gadget UI plan, which adds the detail pane to launcher views (2026-11-20). The gadget UI architecture (section 9.10, point 7) says the selected item's detail "can also go into the active option's description, at most 500 characters". The text field's `ActiveOption` (`crates/torchsnap-ui/src/text/text_field.rs`, around lines 311-320) has key, label, position and size, and no description. A VoiceOver user therefore hears the row label of a clipboard entry but not its detail without tabbing into the detail pane.

## Proposal

- Add `description: Option<SharedString>` to `ActiveOption` and write it into the option node.
- The launcher fills it from the shown detail's first text, code or markdown leaf, cleaned and cut to 500 characters, and only while the detail's `for` key equals the selection.

## Tests

- The description follows the detail as the selection moves.
- It is absent while the detail is loading, that is while the detail's `for` key differs from the selection.
- It is cut at 500 characters.

## Relations

- Depends on: [Add large collections, the grid and the detail pane to launcher views](01M7V7S7GEAMJ0HYW73H71H8DN-add-large-collections-the-grid-and-the-detail-pane-to-launcher-views.md)
