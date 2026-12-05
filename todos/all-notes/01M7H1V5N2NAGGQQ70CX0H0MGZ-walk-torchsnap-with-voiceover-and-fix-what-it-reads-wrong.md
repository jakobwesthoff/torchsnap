---
title: "Walk Torchsnap with VoiceOver and fix what it reads wrong"
kind: chore
component: ui
impact: high
origin: review
tags: [accessibility, gpui-rewrite]
---
# Walk Torchsnap with VoiceOver and fix what it reads wrong

No VoiceOver pass has been made. The accessibility work so far is based on the code and on tests of what each component hands to GPUI, not of what macOS then reads from the AccessKit tree. Until a person has walked every window, the docs must not claim screen reader support.

## What to check

One walk over the launcher, settings (General, Gadgets, a gadget page), console, welcome and update windows with the Accessibility Inspector open. Questions that code reading could not answer:

- Order of the nodes, and duplicate announcements of a label that is also a group name. `Row` names its text group with the label and the description and the control next to it, for example the switch, also has the label, so a row may be read twice. Adjust `Row` if it is noisy.
- Whether zero-size status nodes are announced at all: the launcher selection and "No results", the shortcut recorder's "Shortcut set to ...", the welcome page change, the console "Record copied".
- Whether the launcher footer's status node and the nested hint groups ("Return, Open") read twice.
- Whether the modal hides the window behind it from the VoiceOver cursor (`Accessible` writes `set_modal` and `set_hidden`; GPUI has no `aria-modal` at the pin).
- The text field nodes: typed characters echoed, deletions read, caret moves read.

## Done when

Each question has an answer written into the todo it belongs to or into a new todo, and the walk is repeated before a release that claims accessibility.

## Added 2026-11-17 (shared control states, gpui-rewrite e5c8d68a)

- In the gallery's "Shared states / disabled" story, each disabled control (button, switch, checkbox, filter pill, segmented control, select, slider, drop zone, text field) is announced as disabled.
- In a segmented control, the chosen segment reads as on (toggled) and the others as off. The test platform builds no accessibility tree, so only the node flags are tested.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
