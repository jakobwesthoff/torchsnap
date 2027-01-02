# 11. Show the action hints on one line of the footer and put the rest in a list

Date: 2026-03-25

## Status

Accepted

## Context

The footer of the launcher shows which keys do something with the selected
entry. Each hint is a key with the name of its action, such as "↵ Open". An
entry can have six actions (ADR 10), and a hint for Escape and one for
scrolling can join them. The labels come from the gadget and can be long. So
not every set of hints fits into the width of the card.

An action can also fail, and the launcher has to tell the user about it.

## Decision

**The hints stand on one line, and the footer keeps its height.** The hint
of the primary action is on the left, the others are on the right. Which of
them fit follows from the width of the card. The footer shows as many as it
can, and "... N more" stands for the rest. Only when the primary hint alone
is wider than the footer does it get cut.

**"... N more" opens a list of the hidden hints** as soon as the pointer is
on it or when it is clicked. A click on a row of the list does what the key
does. The list is for the pointer:

- The keyboard does not open it. The hidden actions still run by their keys.
- Escape keeps its usual meaning while the list is open.
- It closes when the pointer leaves it, and on a click on a row or outside.

The hints that are on the line cannot be clicked.

**The list may reach beyond the card, but not beyond the window.** A card
with a single row is too low for a list with several hints. The launcher
window is larger than the card, as it keeps room for the tallest card and
for the mascot (ADR 22). So the list opens below "... N more" when it fits
there, else on the side with more room, and scrolls only when that is not
enough. A click on it counts as a click in the launcher, also where it lies
outside the card. A click elsewhere outside the card would close the
launcher.

**A failed action takes the place of the hints.** The footer then shows one
red line with the title of the entry and a sentence that says what did not
work and why (ADR 216), such as "Safari: Could not open the application: no
such file". The next key press brings the hints back.

## Consequences

- The list can cover the rows of the results, and above a tall card also the
  space of the mascot.
- While the footer shows a failure, it names no keys. They still work.
