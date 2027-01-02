# 12. Use a keyboard-first interaction model and start every show with an empty query

Date: 2026-03-25

## Status

Accepted

## Context

The user opens the launcher with a shortcut, types a few letters, runs a
result and is back in their work. People who know it want nothing in their
way. People who are new to it still have to learn how it works. The mouse
and the keyboard should both work, and neither should feel like an
afterthought.

How the two share the launcher affects every feature that shows up in it. So
does the question of what the launcher remembers from the last time it was
open.

## Decision

**Every action can be reached with the keyboard alone.** The mouse can
select and run entries and scroll, but nothing in the launcher requires it.
A few extras are for the mouse alone. A double click on the mascot shows a
short text about it, and the pointer opens the list of the hints that don't
fit into the footer (ADR 11). Keys mean the same in every gadget: Return
runs the primary action of an entry (ADR 10), the arrows move the selection,
and Escape goes a step back or closes the launcher (ADR 8).

**A mouse that lies still selects nothing.** A row can appear under the
pointer because the launcher opens there or the list changes. So the pointer
selects a row only once it moves. When the user moves the selection with a
key, a small move of the mouse inside the same row does not take it back.

**Each show starts empty.** When the launcher closes, it forgets the query,
the selection and the message in the footer, whether the user ran something
or not. It offers no history of earlier queries either.

**The launcher goes when the user turns to something else.** It closes as
soon as its window loses the keyboard focus, and this clears it too.

## Consequences

- The user cannot go on where they left off. The launcher is meant for quick
  lookups.
- Whoever adds a feature to the launcher checks that it can be used without
  the mouse.
- Only the control method `hide`, which is there for tests and scripts
  (ADR 74), keeps the query for the next show.
