---
title: "Escape in the developer console clears an active source or operation filter"
kind: improvement
component: ui
origin: request
tags: [gpui-rewrite, ux]
---
# Escape in the developer console clears an active source or operation filter

Jakob's request (2026-11-18): the developer console has a key that shows only the selected record's operation (`O`), and one for its source (`S`), but no key gets out of that view again. Escape should clear such a filter while one is active.

## Current state

`crates/torchsnap-app/src/windows/console/keys.rs`, the key table: `S` runs `FilterBySource` (`model.only_source`), `O` runs `FilterByOperation` (`model.set_operation`). No console binding handles Escape. Leaving the filtered view takes the mouse.

## Suggested behaviour

- With the record list focused and a source or operation filter active, Escape clears that filter. The selected record stays selected and scrolls into view.
- With no such filter active, Escape behaves as it does without this change.
- Whether one Escape clears both filters at once or one at a time, and whether it also clears the text of the filter field, is decided in the plan. Ask Jakob if the plan cannot settle it from his request.
- The key help table (the `KeyGroup` list) shows the new key, and the needs condition hides it when nothing is filtered.

## Test

A console test sets an operation filter with `O`, presses Escape and expects every record back; the same for `S`; a test without a filter expects Escape to change nothing.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
