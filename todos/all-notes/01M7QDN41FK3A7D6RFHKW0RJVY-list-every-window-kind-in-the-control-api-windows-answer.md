---
title: "List every window kind in the Control API windows answer"
kind: improvement
component: backend
origin: request
tags: [gpui-rewrite, api-design]
---
# List every window kind in the Control API windows answer

Jakob's decision (asqr 2026-11-18): the Control API's `windows` method is reshaped. In the GPUI build a hidden launcher is no window, so `main` appears only while shown, `visible` is always true and `title` is always empty; the answer no longer says anything useful. The new answer lists every window kind, always, with whether it is open and focused, and its title.

## Decided shape

- One entry per window kind, always: `main` (launcher), `settings`, `devtools`, `update`, `welcome`, sorted by label.
- Fields: `label`, `open` (boolean), `focused` (boolean), `title` (the title the app gives the window: "Torchsnap", "Torchsnap Settings", "Developer Tools", "Welcome to Torchsnap", the update window's title; set when the window is created, `launcher/mod.rs` `set_window_title`, the `TitlebarOptions` of the other windows). Jakob asked why titles could not be read: they can, from what the app sets, so they stay.
- `visible` is removed (`status` answers whether the launcher shows).

## Current state

`crates/torchsnap-core/src/control/handlers/windows.rs`, `crates/torchsnap-app/src/adapters/control_host.rs` (`windows`, `registry::list`), `docs/control-api.md` section `windows`, `crates/torchsnap-app/tests/control.rs` (uses `windows`).

## Done when

The handler, the registry list, the docs section and its example, and the control tests follow the shape above; a CHANGELOG entry under Changed describes the difference to 0.16.0.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
