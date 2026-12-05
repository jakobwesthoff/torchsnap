---
title: "Cmd+W does nothing in the Settings window"
kind: bug
component: ui
impact: high
origin: request
tags: [gpui-rewrite]
---
# Cmd+W does nothing in the Settings window

Jakob reported it on 2026-11-17 in his checks of the release bundle built from gpui-rewrite (asqr 01M7MNTJ8E9CCWDS36KMPTW609, answered 13:22). With only the Settings window open, Cmd+W does nothing ("cmd-w is doing nothing when the settings are open"). Expected: the window closes and typing goes to the app that was frontmost before.

## Problem

The binding exists: `crates/torchsnap-app/src/keymap.rs:20` maps `cmd-w` to the `CloseWindow` action, and `crates/torchsnap-app/src/actions.rs:35` handles it with `close_active_window`, which has tests on the test platform (`close_window_closes_the_active_window`). In the real app the press has no effect, so either the key never reaches the action (focus outside any element that dispatches it, a context the binding does not match, or an Accessory app without a key window), or `close_active_window` finds no active window. Not reproduced in a test yet.

## Suggested approach

Reproduce first: a test that opens the Settings window the way the app does (its root and initial focus) and dispatches `cmd-w` as a keystroke, not as the action. If that passes, the cause is platform side (key window or menu), and the investigation continues with the bundle when Jakob is away from the machine. The follow-up check from the same session (typing reaches the previous app after Cmd+W) can only be run once this works.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
