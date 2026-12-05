---
title: "Keyboard focus is lost when the focused button or modal disappears"
kind: bug
component: ui
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility, ux]
---
# Keyboard focus is lost when the focused button or modal disappears

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings S2-3, S2-6 and S1-7, at `542da996`). When the element that holds keyboard focus vanishes from the next frame (a footer button replaced on a phase change, a Retry button that turns into a notice, a modal that closes), GPUI dispatches keys from the root of the dispatch tree, which does not carry the window's key context. Escape, Return and Tab then stop working until the user clicks. This is a hypothesis read from the GPUI source: write the tests first.

## Problem

GPUI at Zed `faf8f0b6`, `crates/gpui/src/window.rs` `focus_node_id_in_rendered_frame` (around line 6507-6515): when the focused id is not in the rendered frame, it falls back to `root_node_id()`. The windows bind their keys only under their own context, set on their root div together with `track_focus`.

Places where this happens:

- Update window (S2-3): `crates/torchsnap-app/src/windows/update/mod.rs` binds Escape, Return and Tab/Shift-Tab under `UpdateWindow` only (around lines 66-69, context and `track_focus` around 316-317). The footer buttons change with the phase (`words.rs` `choices()` returns none or only Close in Checking, Downloading, Installing). Nothing re-focuses `self.focus` on a phase change; only `new()` and `reopen()` call `window.focus`. The test `escape_closes_in_every_phase_even_while_work_runs` passes because its focus stays on the root. The module doc promises "Escape closes in every phase".
- Settings window (S2-6): `windows/settings/mod.rs` binds Tab/Shift-Tab under `Settings` only. The failed-start banner's Retry button becomes a "Retrying <name>..." notice without action once pressed (around lines 112-146), and the restart bar disappears after "Restart now" or undo.
- Modal (S1-7): `crates/torchsnap-ui/src/overlay/modal.rs` (around lines 154-176) moves focus in on open but restores nothing on close; its handles live in keyed state dropped with it. The settings window focuses once at open (`settings/mod.rs`, around lines 125-128) and its own comment says that without a focused element Tab and the keymap reach nothing.

`crates/torchsnap-ui/src/controls/confirm_button.rs` (around lines 121-129) already works around exactly this case for ConfirmButton.

## Impact

A keyboard or VoiceOver user tabs to "Check Now" or "Install and Restart", or presses Retry or closes the install review with Escape, and from then on the window takes no keys. The update window can then only be closed with the mouse or Cmd-W.

## Suggested fix

One generic recovery instead of per-component workarounds: a helper in torchsnap-ui next to `move_focus` that, after a frame is rendered, checks whether the focused handle still exists in the window's tree and, only when it is gone, focuses the window root. It must not take focus from a text field or modal that legitimately holds it. Modal stores the focused handle on first draw and restores it on close, falling back to the window root. Update and Settings use the helper. ConfirmButton's workaround stays until the helper's tests cover its Return-confirm and Escape-cancel cases.

## Test

Write these first; if one passes as is, keep it and drop that part of the fix:

- Update: open in Idle, Tab to "Check Now", announce Checking, `run_until_parked`, press escape, assert closed. Same with Available, focus Install, announce Downloading.
- Settings: a gadget with an enable failure, Tab to Retry, press Return, `run_until_parked`, press Tab, assert focus moved inside the window.
- Modal: focus a control behind, open the install review, press escape, assert the original control is focused and Tab moves on.
