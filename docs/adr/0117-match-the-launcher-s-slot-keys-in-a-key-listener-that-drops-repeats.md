# 117. Match the launcher's slot keys in a key listener that drops repeats

Date: 2026-11-29

## Status

Accepted

Amends [75. Bind every key from one table and draw shown keys from it](0075-bind-every-key-from-one-table-and-draw-shown-keys-from-it.md)

Amends [105. Run launcher views as gadget sessions](0105-run-launcher-views-as-gadget-sessions.md)

## Context

A key that stays down repeats on the platform, and GPUI marks each repeat
with `KeyDownEvent::is_held`. Only the host's confirmation dropped
repeats. A held Return whose press opened a gadget's kit dialog repeated
into the dialog and confirmed it, and with "Confirm destructive actions"
off a held Cmd+Backspace ran the delete slot on every repeat.

GPUI (rev `faf8f0b`, `Window::dispatch_key_event`) runs the bindings of
a keystroke first and the key listeners only when no binding's handler
took the key. The handler of a binding gets the action, not the event,
so it cannot tell a repeat from a press. In a launcher view Return runs
the selected actionable through the Primary slot's binding, a kit
dialog's confirm button included, since the focus stays outside the
dialog's buttons or on their group.

## Decision

Under an overlay, the host's confirmation or a view's, a repeat of
Return or Space presses nothing. A slot key runs its slot once per
press, in the result list and in a view.

One `capture_key_down` listener on the launcher window's root,
`Launcher::key_rule`, does both. It drops a repeat of Return or Space,
with any modifiers, while an overlay shows. It matches the slot keys
itself: `actions::slot_keys` builds them from `slots::slot_key` and the
key context each slot needs, and the rule matches a key down against
them with GPUI's `KeyBinding::match_keystrokes` and the predicate's
`depth_of` on `Window::context_stack`, as the keymap would. A match
stops the key; a press runs the slot, a repeat runs nothing. Any other
key goes on, so a held letter still repeats into the search field.

The slot keys are therefore not in `keymap::all_bindings()`. ADR 75 holds
for every other key. `slots::slot_key` stays the one table of the slot
keys, for the footer's key caps and for the rule. The confirmation's
own key listener answers a press and leaves repeats to the rule.

## Consequences

GPUI's keystroke observers skip a key a listener stopped, so the rule
clears the footer line itself before it runs a slot.

A binding in a deeper context with the same keystroke still runs before
the rule. The text field binds Cmd+Backspace only under
`TextField && !slot_delete` for that reason, and its Return (`Submit`)
passes the key on.

A test that runs a slot by key needs no key up, as with a binding:
`simulate_keystrokes` sends a press with `is_held` false.
