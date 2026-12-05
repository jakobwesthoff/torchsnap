---
title: "Rename host_path and selected_host to names that say what the value is"
kind: refactor
component: ui
origin: discussion
tags: [gpui-rewrite]
---
# Rename host_path and selected_host to names that say what the value is

Jakob, 2026-12-01 (asqr rounds 119 and 122, reviewing the `query_preview` plan): the name "host path" is badly chosen because it does not say what it is. The value is the path of a selectable entry in a view's tree as the host's tables key it: the root segment, then the keys of the keyed ancestors, then the entry's own key, for example `/#0/rows/b` (the renderer's path with its root segment cut off). It keys the `actionables` table of a tree (`ActionableEntry` in `crates/torchsnap-host-api/src/views/tree.rs`).

## Where (counted 2026-12-01)

All in `crates/torchsnap-app`: `host_path` about 17 times (the functions `ViewOwner::host_path` in `src/views/owner.rs` and `Keyboard::host_path` in `src/views/keyboard.rs`, the parameter in `Keyboard::render_path`, uses in `windows/launcher/view.rs`, `windows/launcher/view_panel.rs`, `windows/settings/page_view/view_item.rs`, two tests), and `Launcher::selected_host` 7 times in `windows/launcher/view.rs`. One more match, `crates/torchsnap-caps/src/command_tests.rs`, is about the HOME path and unrelated.

## To do

Choose one name for the value and its functions (for example "entry path": `entry_path`, `selected_entry_path`), rename them with their doc comments, and check that the `query_preview` work (`ViewOpen.dismissed_entry`) reads consistently with it. A pure rename, no behaviour change.

## Decided (Jakob, asqr rounds 136 and 138, 2026-12-01)

The value keys more than selectable entries (markdown nodes and overlays too: `views/owner.rs`), so "entry path" would mislead. The new names: `ui_tree_path` for the value and the functions (`ViewOwner::host_path`, `Keyboard::host_path`, the parameter of `Keyboard::render_path`), `selected_ui_tree_path` for `Launcher::selected_host`, with their doc comments and the test names that say "host path".
