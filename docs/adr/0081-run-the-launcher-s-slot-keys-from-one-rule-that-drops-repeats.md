# 81. Run the launcher's slot keys from one rule that drops repeats

Date: 2026-11-17

## Status

Accepted

## Context

An entry in the launcher can have several actions, each in a slot with a
fixed key (ADR 10). Return runs the primary action, for example, and
Cmd+Backspace on a Mac or Ctrl+Backspace on Linux deletes.

While the user keeps a key down, the system sends it again and again. In the
search field this repeats a letter, as it should. But a held delete key
would run the delete action on every repeat. And a Return that opens a
dialog of a gadget would go on into the dialog and confirm it.

GPUI, the UI framework, marks each repeat in the key event. But the handler
of a key binding gets only the action and not the event. So it cannot tell a
repeat from a press.

## Decision

The slot keys are no key bindings. One listener on the root of the launcher
window, `Launcher::key_rule`, sees the key events and decides:

- **A slot key runs its slot once per press.** The repeats run nothing. This
  is the same in the result list and in a view.
- **A held Return or Space presses no button in a dialog.** While a
  confirmation or a dialog of a view is open, the rule drops the repeats of
  both keys, whatever modifiers are down with them.
- **Every other key goes on.** So a held letter still repeats in the search
  field.

The rule takes the keys from `slots::slot_key`, the same function that the
footer uses to show them. So the footer names the key that runs. Return
always belongs to the launcher. Every other slot key counts only while the
selected entry has an action in that slot, and goes on to the search field
when it has none.

## Consequences

- GPUI runs bindings before listeners. So a binding with the key of a slot
  wins over the rule. Whoever adds one has to give it a condition, as the
  delete keys of the text field have one (ADR 80).
- The slot keys are not in `keymap::all_bindings` with the other keys.
- A key that the rule stopped does not reach GPUI's observers of keys, which
  otherwise end a failure message in the footer (ADR 11). The rule ends it
  itself.
