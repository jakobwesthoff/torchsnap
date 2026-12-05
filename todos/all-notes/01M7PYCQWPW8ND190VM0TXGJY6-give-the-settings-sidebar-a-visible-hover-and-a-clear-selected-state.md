---
title: "Give the settings sidebar a visible hover and a clear selected state"
kind: improvement
component: ui
origin: request
tags: [gpui-rewrite, ux]
---
# Give the settings sidebar a visible hover and a clear selected state

Jakob's request (2026-11-18): the categories in the settings sidebar need a highlight on hover and a selection background when active. He would like the selected entry to flow visually into the page on the right that it shows, if that can be styled neatly. Otherwise a plain background change with rounded corners.

## Current state

`crates/torchsnap-ui/src/layout/sidebar.rs`, `SidebarItem`'s render (around line 403): the item has `rounded(8)`, the selected one gets `palette.selection` and the others hover at half of it. In `crates/torchsnap-ui/src/theme/colors.rs`, light `selection` is orange at 10 % alpha and dark `selection` is #2a2a2c, so both barely show against the sidebar, and the hover at half of that shows even less. The same `Sidebar` component is used outside settings (the gallery), so a change reaches every sidebar.

## Plan

1. Sketch two variants as screenshots, light and dark, hovered and selected: (a) the selected entry joined to the content area (same fill as the page, its edge open towards it), (b) a stronger rounded background for selected and a visible but lighter one for hover.
2. The lead puts both to Jakob; he picks. This is a look decision, not the agent's.
3. Implement the pick with reference images and the contrast checks of the colour tests (non-text contrast of the selected fill against the sidebar).

The sidebar items draw their focus ring through a `RingGroup` (`crates/torchsnap-ui/src/focus_ring.rs`), because they sit 2 px apart and a later item's fill would cover it; a stronger selected fill keeps that need. Two known limits of the ring there: an item that `scroll_to_item` scrolls flush to the scroll area's edge loses 4 px of its ring to the clip, and the scrollbar thumb, while shown, paints over the ring's right edge. If the new look changes the item insets, fix both with it.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
