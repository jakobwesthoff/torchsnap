---
title: "Walk Torchsnap with VoiceOver and fix what it reads wrong"
kind: chore
component: ui
impact: high
horizon: someday
origin: review
tags: [accessibility, gpui-rewrite]
---
# Walk Torchsnap with VoiceOver and fix what it reads wrong

No full VoiceOver pass has been made. Jakob's hand check of VoiceOver on the launcher's text field passed with GPUI 0.3.0 (2026-12-10); which of the points below it covered is not recorded. The accessibility work so far is based on the code and on tests of what each component hands to GPUI, not of what macOS then reads from the AccessKit tree. Until a person has walked every window, the docs must not claim screen reader support.

## What to check

One walk over the launcher, settings (General, Gadgets, a gadget page), console, welcome and update windows with the Accessibility Inspector open. Questions that code reading could not answer:

- Order of the nodes, and duplicate announcements of a label that is also a group name. `Row` names its text group with the label and the description and the control next to it, for example the switch, also has the label, so a row may be read twice. Adjust `Row` if it is noisy.
- Whether zero-size status nodes are announced at all: the launcher selection and "No results", the shortcut recorder's "Shortcut set to ...", the welcome page change, the console "Record copied".
- Whether the console record counter, a status node whose label changes with every batch, is announced at all while a gadget logs in a loop (the code says no: `accesskit_macos` announces only nodes with a value and a live setting, which GPUI itself never writes; `torchsnap-ui` has had `Accessible::announcement` since 2026-12-05, which does, but no status node of the app uses it yet). See the todo "Check with VoiceOver whether the console record counter announces".
- Whether the launcher footer's nested hint groups ("Return, Open") read twice, and the launcher's notice line, which is a `Role::Alert` (a `Role::Status` while busy) since `launcher_notice.rs` (its `line` function, checked 2026-12-05); the todo that was to give the footer's error line a status node no longer exists.
- Whether the modal hides the window behind it from the VoiceOver cursor (`Accessible` writes `set_modal` and `set_hidden`; GPUI has no `aria-modal` at the pin).
- The text field nodes: typed characters echoed, deletions read, caret moves read.

## Done when

Each question has an answer written into the todo it belongs to or into a new todo, and the walk is repeated before a release that claims accessibility.

## Added 2026-11-17 (shared control states, `f0efa04b`)

- In the gallery's "Shared states / disabled" story, each disabled control (button, switch, checkbox, filter pill, segmented control, select, slider, text field) is announced as disabled.
- In a segmented control, the chosen segment reads as on (toggled) and the others as off. The test platform builds no accessibility tree, so only the node flags are tested.

## Added 2026-11-17 (focus kept in the window)

- After a phase change in the update window, or at the Retry notice in Settings, keyboard focus goes to the window root, which has no role or label of its own. Check what VoiceOver announces then: the window or nothing useful instead of a control.
- Closing a modal returns keyboard focus to the control that opened it, also after the install review went from waiting to ready. Check that the VoiceOver cursor lands on that control and not on the window.
- A Select closes when keyboard focus leaves it. Check that moving on with VO keys instead of Tab closes the list and that it is then read as collapsed.

## Revisit when

Towards 1.0. Jakob parked the walk far back on 2026-12-08 (asqr round 232); it does not gate 0.17.0.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
