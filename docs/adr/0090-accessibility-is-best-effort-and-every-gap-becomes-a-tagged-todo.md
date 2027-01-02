# 90. Accessibility is best effort and every gap becomes a tagged todo

Date: 2026-11-15

## Status

Accepted

## Context

People who can't see the screen or can't use a mouse work with a screen
reader, such as VoiceOver on macOS, or with the keyboard alone. For that,
each control has to say what it is and what it is called, and the keyboard
has to reach it.

Torchsnap draws all its controls itself with the UI framework GPUI
(ADR 78), so none of this comes from the system. GPUI tells a screen reader
about an element only when the element has an id and a role, such as
"button". A control that shows no text needs a label as well.

## Decision

Accessibility is best effort: each control follows the rules below, and no
change has to be tried with a screen reader before it lands. A gap that
can't be closed cheaply becomes a todo with the tag `accessibility`.

The rules hold for every interactive control of `torchsnap-ui`, the crate
with Torchsnap's own controls:

- It sets a role. When no visible text names it, its constructor requires a
  label, so it can't be built without a name.
- The Tab key reaches it, and it then shows a ring around itself. Space or
  Enter activates it. Every window can be used with the keyboard alone.
- A test checks its role and its label, and another one that Tab reaches it
  and that the ring shows. Each window with a form also has a test for the
  order in which Tab goes through it.

Two kinds of buttons are an exception. They have a role and a label, but Tab
does not stop at them:

- the buttons that Torchsnap draws into a title bar, such as Close
  (ADR 155);
- "... N more" in the footer of the launcher and the list behind it, as the
  actions in the list run by their keys (ADR 11).

## Consequences

- The tests check what a control hands to GPUI, and not what a screen reader
  gets. GPUI builds the information for the screen reader only while one is
  connected.
- Gaps collect as todos until somebody goes through the app with a screen
  reader. One is the handle that changes the width of a column in the
  developer console. It works only with the mouse
  (`01MBA6MZN0RDQPWMFR1099RJ15-resize-a-console-column-with-the-keyboard.md`).
- `docs/development.md`, "Accessibility", has the helpers for new controls.
