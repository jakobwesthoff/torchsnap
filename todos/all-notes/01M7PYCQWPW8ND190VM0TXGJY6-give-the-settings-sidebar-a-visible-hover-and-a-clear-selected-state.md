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

Wait for rw-contrast to merge first: it changes the palette and draws the focus ring on sidebar rows.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
