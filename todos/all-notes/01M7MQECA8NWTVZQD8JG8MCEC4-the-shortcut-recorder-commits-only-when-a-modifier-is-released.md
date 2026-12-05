---
title: "The shortcut recorder commits only when a modifier is released"
kind: bug
component: ui
origin: request
tags: [gpui-rewrite]
---
# The shortcut recorder commits only when a modifier is released

Jakob reported it on 2026-11-17 in his checks of the release bundle built from gpui-rewrite (asqr 01M7MNTJ8E9CCWDS36KMPTW609, answered 13:22). Recording Cmd+Shift+Space: after releasing Space the recorder was still recording; the shortcut was set only when he then released Cmd (with Shift still held), or, in a second try, Shift. He marked the check as a problem.

## Expected

The shortcut is set when the combination is complete, at the press of the non-modifier key (or at the latest at its release), as macOS's own shortcut fields in System Settings do. Waiting for a modifier release makes the recorder feel stuck and lets a stray modifier change change the result.

## Where

`crates/torchsnap-ui/src/controls/shortcut_recorder.rs` (commit effects around line 313; the handling of a modifier released on its own around line 262), `shortcut_combo.rs`, `shortcut_keys.rs`. The probe notes in the logbook (`plans/rw-probe-windowing.md`, probe 2) asked exactly this question.

## Tests

A recorder test that presses Cmd, Shift, Space (key down), and checks the commit before any key up; a second that releases Space first and checks that the commit happened already; each on its own.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
