---
title: "Welcome and console windows lose their keys when the focused element vanishes"
kind: bug
component: ui
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility, ux]
---
# Welcome and console windows lose their keys when the focused element vanishes

Left over from the 2026-11-17 review finding on lost keyboard focus (S2-3, S2-6, S1-7). The update window, the settings window and the install review modal are fixed by `keep_focus` in `crates/torchsnap-ui/src/actions.rs` and the modal's focus return. The welcome and console windows do not call it yet.

## Problem

When the element that holds keyboard focus is gone from the next frame, GPUI dispatches keys from the root of the dispatch tree, above the window's key context, and nothing bound under that context works until something takes focus. Both windows bind their keys under their own context on a root with `track_focus` (`windows/welcome/mod.rs` around lines 227-228, `windows/console/mod.rs` around lines 724-725), the same setup the fix covers. Which elements in them can vanish while focused (welcome: controls that a step change replaces; console: rows or controls that a filter or a mode change removes) is not checked yet.

## Suggested fix

Call `torchsnap_ui::actions::keep_focus(&focus, window, cx)` in each window's constructor and keep the returned `Subscription` with the window's other subscriptions. Tests as for the update window: focus a control, remove it, press a key bound under the window's context, assert it runs and that the window root has focus.

## Impact

A keyboard or VoiceOver user loses Tab and the window's keys in these two windows after the focused element goes, until a click.
