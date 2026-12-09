# 72. Keep the list of the footer's hidden hints inside the launcher window, not the card

Date: 2026-12-09

## Status

Accepted

Amends [6. Dispatch entry actions through gadget commands in fixed slots](0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

## Context

ADR 6 keeps the list that "… N more" opens inside the card
(`HintBar::list_within`), and the list scrolls when the card has less room
than it needs. Since ADR 71 a view is as tall as its content, and the result
list's card was already as tall as its rows, so a card can be one row high.
The list then scrolled in a popover shorter than its rows: in a card of one
result, about three and a half of five hidden hints showed.

The launcher window is larger than the card: it holds the mascot's headroom
above the card, room for the tallest card and the shadow pad, and its parts
outside the card are transparent. The list was kept inside the card only so
that the window's edges never cut it off.

## Decision

The list of the hidden hints stays inside the launcher window. It may reach
beyond the card and the view. It opens above or below "… N more", on the
side where the window has more room, and scrolls only when that side has
less room than it needs. It ends at the hint's right edge when the hint
stands in the window's right half. `HintBar` takes no area: the list always
uses the window's bounds.

The list covers what lies under it, so a click on it outside the card runs
its row and does not reach the window's handler that dismisses the launcher.
The pointer may leave the card for the list without closing it.

This amends ADR 6: "The list stays inside the card (`HintBar::list_within`)
and scrolls when the card has less room than it needs" becomes the rule
above.

## Consequences

Below a short card the window keeps the room the tallest card would take,
so the list of a card of one row opens below the card, over the window's
transparent part. A taller card leaves more room above, and the list opens
upwards over the rows and, where it needs to, the headroom of the mascot.
