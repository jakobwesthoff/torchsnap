---
title: "The launcher's text cursor appears long after the window"
kind: bug
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# The launcher's text cursor appears long after the window

Jakob reported on 2026-11-16 (asqr 01M7K0PMZ05YD87B1GZ7NEVS0P, GPUI bundle): "aktuell kommt der \"blinkende\" cursor erst geraume zeit nachdem der launcher bereits angezeigt wird. tippen kann ich schon vorher". The search field takes typing at once, but its caret only shows up a noticeable while after the launcher appeared.

## Problem

Not reproduced yet. Read in the code (2026-11-16): `TextField` (`crates/torchsnap-ui/src/text/text_field.rs`) starts with `cursor_visible: false` and turns it on only in `reset_blink`, which runs from the `cx.on_focus` subscription, on an edit, or on a cursor move; the caret is painted only when `cursor_visible` is true and the handle is focused. Hypothesis (unverified): the launcher focuses the search field while the window is being built, before or in the same frame as the field's focus subscription exists, so no focus event reaches the field, `cursor_visible` stays false, and the caret appears only on the next event that calls `reset_blink` (a later focus change such as the window becoming key, or the first keystroke). Typing works because the focus handle is focused.

## Suggested fix

Red test first: a field that is focused when its window opens paints its caret in the first frame (or `cursor_visible` is true and the blink task runs) without any further event. Then start the blink when the field is focused at creation or first render, for example by checking `focus_handle.is_focused(window)` in the first render and calling `reset_blink`. Check the launcher on screen afterwards (caret visible with the first frame).

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
