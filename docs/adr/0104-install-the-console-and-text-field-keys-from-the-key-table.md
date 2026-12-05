# 104. Install the console and text-field keys from the key table

Date: 2026-11-17

## Status

Accepted

Amends [75. Bind every key from one table and draw shown keys from it](0075-bind-every-key-from-one-table-and-draw-shown-keys-from-it.md)

## Context

ADR 0075 says `keymap.rs` installs every binding from one table. The
console's keys were not in it: the console's init bound them itself, and
bound the text field's keys too, as did the settings init. The launcher's
entry contained the text field's keys as well. The conflict test could
not see the console, and the window inits ran in the start step "windows",
before the keymap step.

A binding in a text field's context is deeper than the launcher's, so
the plain Cmd+Backspace of the text field, installed by the settings
init, won over the launcher's delete slot key whenever the selected
entry had a delete slot.

## Decision

`keymap::all_bindings()` lists the `app` keys, the text field's keys, then
the launcher, console, settings, welcome and update keys and the modal's.
No window init binds keys; `keymap::init` installs the table in the
keymap step.

The text field's keys are one component entry, `keymap::text_field_bindings()`,
shared by every window with a text field, the launcher's search input,
the console's filter and the settings pages' fields included. The
launcher's five readline keys (Ctrl+A, Ctrl+E, Ctrl+U, Ctrl+K, Ctrl+W)
are in that entry. `launcher::bindings()` holds the launcher's own keys
only.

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

## Consequences

Cmd+Backspace in the launcher runs the delete slot of the selected
entry, and edits the query when the entry has none.
