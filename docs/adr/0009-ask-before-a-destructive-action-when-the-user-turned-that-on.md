# 9. Ask before a destructive action when the user turned that on

Date: 2026-03-25

## Status

Accepted

## Context

Some actions in the launcher cannot be undone, such as emptying the Trash.
Return or a key such as Cmd+Backspace runs them at once, like any other
action.

A gadget can mark an action as destructive. Torchsnap's own gadget for
system commands does so for Restart, Shut Down, Log Out and Empty Trash.
What follows from the mark is up to the host, the part of Torchsnap that
runs the gadgets and draws the launcher.

## Decision

**The host asks before it runs a destructive action, but only when the user
wants that.** The switch is in Settings under General, "Confirm destructive
actions". It is off by default, and a destructive action then runs like any
other.

With the switch on, the host opens a dialog over the whole launcher card. It
asks with the label of the action and the title of the entry, such as
"Delete: Shopping list?". When the title already starts with the label, the
title stands alone, as in "Empty Trash?". The host asks for the rows of the
result list and for the entries of a gadget's view (ADR 6).

The dialog takes over the keyboard:

- The focus moves to the button of the action. Tab and the arrow keys move
  between it and Cancel, and Return or Space presses the focused button.
- Escape and Cancel end the question. The focus goes back to the search
  field, and the typed text stays.
- A Return or Space that repeats because the key is held down presses
  nothing. So the Return that opened the question does not also answer it.
- A click elsewhere on the card does nothing. A click outside the card
  closes the launcher and with it the question.

**The answer runs only what the user was asked about.** The question ends
without an answer when the entry changes or goes away. The same happens when
the user types a new query, a view opens or closes, or the launcher hides.

When an entry has changed a moment ago, the launcher drops the key press
that would open the question (ADR 7). It does not check this again when the
user confirms.

## Consequences

- The host asks only for actions that a gadget has marked.
- The inline view, which stands above the result list (ADR 84), is left
  out. Its actions run without a question, whatever their mark.
- While the dialog is open, assistive technology finds only the dialog,
  named by its question, and not the card behind it.
