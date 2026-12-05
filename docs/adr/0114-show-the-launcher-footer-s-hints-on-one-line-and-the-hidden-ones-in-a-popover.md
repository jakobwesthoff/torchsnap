# 114. Show the launcher footer's hints on one line and the hidden ones in a popover

Date: 2026-12-01

## Status

Accepted

Amends [9. Use multi-action model with action palette for result entries](0009-use-multi-action-model-with-action-palette-for-result-entries.md)

## Context

ADR 9 gives the footer bar under the results the job of showing the
selected entry's primary action and a few modifier hints. In the GPUI
build the footer put hints that did not fit onto a second line, and its
card and window reserved room for two lines. An entry with a long title
and every slot filled needs more than two lines at the card's width.

## Decision

- The footer's hints stand on one line. `HintBar::new` decides in the
  prepaint of a canvas, where the frame's width is known, how many of the
  other hints fit beside the primary hint, and replaces the rest with a
  hint "… N more" (the first key cap is "…"). The primary hint is the one
  that is cut when it alone is wider than the bar.
- Pointing at "… N more" or clicking it opens a list of the hidden hints
  as a popover. The list opens at once, without a delay. It closes when the
  pointer leaves the hint and the list, on a click outside, and on a click
  on one of its rows. Escape keeps its meaning while the list is open. The
  keyboard does not open the list.
- A click on a row runs the GPUI action its key is bound to: a slot's
  `RunSlot`, `Cancel` for Escape, `ScrollDetail(true)` for the scroll hint.
  A row of a hint without an action only shows it. The hints that stay on
  the line are not clickable.
- The list stays inside the card (`HintBar::list_within`), and it scrolls
  when the card has less room than the list needs.
- The list shows the hints and runs what their keys run. It is not an
  action palette.
- The footer is `HintBar::HEIGHT` high in every state, and the card and
  the window reserve that height, 24 points less than for two lines.

## Consequences

- The card and the window are 24 points shorter, and a work area gets
  room for a row more in some cases.
- A hidden hint is reachable by pointer, and its key works as before.
- `Popover` gains `within`, `on_leave` and a flex column panel, and
  `HintItem` gains an action.
