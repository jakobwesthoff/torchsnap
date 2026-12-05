---
title: "The settings sidebar does not scroll in a short window"
kind: bug
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# The settings sidebar does not scroll in a short window

Jakob reported on 2026-11-16 (GPUI bundle): "die linke leiste in den settings scrollt nicht, wenn das fenster nicht hoch genug für alle einträge dort ist". With many gadgets the sidebar lists General, Gadgets, the Customization group (Appearance, Frecency, Website Metadata) and one entry per gadget; in a window shorter than the list the lower entries are cut off at the window's bottom edge and cannot be reached with the mouse (his earlier screenshot of Settings, General ends at "Open URL").

## Problem

Read in the code (2026-11-16): `Sidebar::render` in `crates/torchsnap-ui/src/layout/sidebar.rs` draws the groups as children of a plain `flex_col` div with `h_full()`, padding and the traffic-light drag area, without a scroll container, so overflowing items are clipped. The page beside it scrolls through `torchsnap_ui::scroll::ScrollView` (`windows/settings/mod.rs`, `ScrollView::new("settings-page")`).

## Suggested fix

Put the groups into a `ScrollView` that fills the sidebar below the drag area (the drag area and its top padding stay fixed), with the thin scrollbar of the page. When keyboard focus or the selection moves to an item below the visible part (Tab, roving arrows, opening Settings on a gadget's section), scroll it into view. Tests: a sidebar with more items than fit at a small height scrolls to its last item, and selecting the last item reveals it; a story with a short sidebar for the visual references. Check the window's minimum size (`MINIMUM_SIZE` in `windows/settings/window.rs`) still makes sense.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
