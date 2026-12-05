---
title: "Keep long gadget names inside their settings sidebar entry"
kind: bug
component: ui
impact: low
origin: implementation
tags: [gpui-rewrite, ux]
---
# Keep long gadget names inside their settings sidebar entry

Found on 2026-11-16 by the rw-settingsfix package in its audit of fixed heights around text: a sidebar entry (`SidebarItem` in `crates/torchsnap-ui/src/layout/sidebar.rs`) is a button of fixed height `h(32)`, and its label is not truncated. A gadget with a long display name gets an entry whose label wraps onto a second line and runs out of the 32 pt button into the next entry. Read in the code, not seen on screen (no installed gadget has a long enough name).

## Suggested fix

Truncate the label to one line with an ellipsis and show the full name as a tooltip (the accessible name already carries it), or let the entry grow like the settings rows. Test: an entry with a 60-character name at the sidebar's width stays 32 pt high and its text stays inside it; a story with a long name for the references.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
