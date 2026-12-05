---
title: "Fix two limits of the sidebar's focus ring"
kind: bug
component: ui
origin: implementation
tags: [gpui-rewrite, ux]
---
# Fix two limits of the sidebar's focus ring

The sidebar items draw their focus ring through a `RingGroup` (`crates/torchsnap-ui/src/focus_ring.rs`), because they sit 2 px apart and a later item's fill would cover it. Two limits of that ring are known and not fixed (2026-11-18, found while looking at the selected and hover fills):

- An item that `scroll_to_item` scrolls flush to the scroll area's edge loses 4 px of its ring to the clip.
- The scrollbar thumb, while shown, paints over the ring's right edge, because the scrollbar is an overlay child of `ScrollView` painted after the content (`crates/torchsnap-ui/src/scroll/scroll_view.rs`).

The selected and hover fills changed no item inset, so neither limit moved.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
