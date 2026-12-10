# 34. Bind every key from one table and draw shown keys from it

Date: 2026-11-17

## Status

Accepted

Amends [5. Run launcher views as gadget sessions](0005-run-launcher-views-as-gadget-sessions.md)

Amends [6. Dispatch entry actions through gadget commands in fixed slots](0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

Amends [7. Use keyboard-first interaction model with frecency ranking](0007-use-keyboard-first-interaction-model-with-frecency-ranking.md)

Amended by [76. Keep keys in key tables with a column per system](0076-keep-keys-in-key-tables-with-a-column-per-system.md)

## Context

Keys appear in two places: the key map that binds them and the UI that
shows them (the tray menu, the launcher footer, tooltips). When both
spell a key separately, they drift apart.

A binding in a text field's context is deeper than the launcher's, so a
plain Cmd+Backspace of the text field won over the launcher's delete slot
key whenever the selected entry had a delete slot.

A key that stays down repeats on the platform, and GPUI marks each repeat
with `KeyDownEvent::is_held`. Only the host's confirmation dropped
repeats. A held Return whose press opened a gadget's kit dialog repeated
into the dialog and confirmed it, and with "Confirm destructive actions"
off a held Cmd+Backspace ran the delete slot on every repeat.

GPUI (`Window::dispatch_key_event`) runs the bindings of a keystroke
first and the key listeners only when no binding's handler took the key.
The handler of a binding gets the action, not the event, so it cannot
tell a repeat from a press. In a launcher view Return runs the selected
actionable through the Primary slot's binding, a kit dialog's confirm
button included, since the focus stays outside the dialog's buttons or
on their group.

## Decision

`keymap::all_bindings()` lists every binding of the app except the
launcher's slot keys (below): the `app` keys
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
slot, and the slot key runs in the launcher with one. Ctrl+U of the
entry is bound in `TextField && !detail_overflow` for the same reason:
while a launcher view's detail overflows, Ctrl+U scrolls it.

The tests of the table check that every binding parses, that no two
bindings share a keystroke and a context, that the table has every key
of the console and of the text field once, that no text-field keystroke
is an `app` keystroke, and that every binding without a context has a
handler. Each window module's own tests check that its bindings have a
handler on the path from the focused element; the text-field entry is
checked in the launcher, the console filter and a settings field.

The launcher's slot keys come from `slots::slot_key`, the one table of
them, which draws the footer's key caps (ADR 6) and feeds the rule below.
The result list follows the pointer only when it moved to another row,
and a key press that moved the selection stays in force until then
(`HoverGate`, ADR 7).

The slot keys are not in `keymap::all_bindings()`. One
`capture_key_down` listener on the launcher window's root,
`Launcher::key_rule`, matches them and drops repeats. It drops a repeat
of Return or Space, with any modifiers, while an overlay (the host's
confirmation or a view's) shows. It matches the slot keys itself:
`actions::slot_keys` builds them from `slots::slot_key` and the key
context each slot needs, and the rule matches a key down against them
with GPUI's `KeyBinding::match_keystrokes` and the predicate's
`depth_of` on `Window::context_stack`, as the keymap would. A match
stops the key: a press runs the slot once, a repeat runs nothing. Any
other key goes on, so a held letter still repeats into the search field.
The confirmation's own key listener answers a press and leaves repeats to
the rule. GPUI's keystroke observers skip a key a listener stopped, so
the rule clears the footer line itself before it runs a slot.

A binding in a deeper context with the same keystroke still runs before
the rule, so the text field's Cmd+Backspace carries the condition above,
and its Return (`Submit`) passes the key on. A test that runs a slot by
key needs no key up, as with a binding: `simulate_keystrokes` sends a
press with `is_held` false.

## Consequences

A window that adds keys exports a `bindings()` function and the table
lists it. User-editable keymaps are not part of this decision.

Cmd+Backspace in the launcher runs the delete slot of the selected
entry, and edits the query when the entry has none.
