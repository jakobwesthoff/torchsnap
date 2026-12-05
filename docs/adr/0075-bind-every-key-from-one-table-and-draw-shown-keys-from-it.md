# 75. Bind every key from one table and draw shown keys from it

Date: 2026-11-17

## Status

Accepted

Amended by [117. Match the launcher's slot keys in a key listener that drops repeats](0117-match-the-launcher-s-slot-keys-in-a-key-listener-that-drops-repeats.md)

Amends [55. Dispatch entry actions through gadget commands in fixed slots](0055-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

Amends [10. Use keyboard-first interaction model with frecency ranking](0010-use-keyboard-first-interaction-model-with-frecency-ranking.md)

## Context

Keys appear in two places: the key map that binds them and the UI that
shows them (the tray menu, the launcher footer, tooltips). When both
spell a key separately, they drift apart.

A binding in a text field's context is deeper than the launcher's, so a
plain Cmd+Backspace of the text field won over the launcher's delete slot
key whenever the selected entry had a delete slot.

## Decision

`keymap::all_bindings()` lists every binding of the app: the `app` keys
(`app_bindings()`), the text field's keys (`text_field_bindings()`), then
the launcher, console, settings, welcome and update keys, each from the
`bindings()` function of its window module, and the modal's. No window
init binds keys. `keymap::init` installs the table in the keymap step.

The keystrokes of the `app` keys are constants of `keymap.rs`, and UI that
shows one derives its label from the constant (`keymap::accelerator` for
the tray menu). The `app` keys are Cmd+Q, Cmd+W, Cmd+M, Cmd+, and, in
every window, Cmd+H and Opt+Cmd+H.

The `app` actions (Quit, CloseWindow, Minimize, OpenSettings,
OpenConsole, CheckForUpdates, HideApp, HideOthers) are global actions
registered by `actions::init`. Cmd+W dismisses the launcher through its
control and otherwise closes the active window through `registry::close`.

The text field's keys are one component entry, shared by every window
with a text field: the launcher's search input, the console's filter and
the settings pages' fields. The launcher's five readline keys (Ctrl+A,
Ctrl+E, Ctrl+U, Ctrl+K, Ctrl+W) are in that entry. `launcher::bindings()`
holds the launcher's own keys only.

In the entry, Cmd+Backspace is bound in the context
`TextField && !slot_delete`. `slot_delete` is the key the launcher's
context carries while the selected entry has a delete slot, so the field
takes Cmd+Backspace in every window and in the launcher without a delete
slot, and the slot key runs in the launcher with one.

The tests of the table check that every binding parses, that no two
bindings share a keystroke and a context, that the table has every key
of the console and of the text field once, that no text-field keystroke
is an `app` keystroke, and that every binding without a context has a
handler. Each window module's own tests check that its bindings have a
handler on the path from the focused element; the text-field entry is
checked in the launcher, the console filter and a settings field.

The launcher's slot keys come from `slots::slot_key`, which binds them
and draws the footer's key caps (ADR 55). The result list follows the
pointer only when it moved to another row, and a key press that moved
the selection stays in force until then (`HoverGate`, ADR 10).

## Consequences

A window that adds keys exports a `bindings()` function and the table
lists it. User-editable keymaps are not part of this decision.

Cmd+Backspace in the launcher runs the delete slot of the selected
entry, and edits the query when the entry has none.
