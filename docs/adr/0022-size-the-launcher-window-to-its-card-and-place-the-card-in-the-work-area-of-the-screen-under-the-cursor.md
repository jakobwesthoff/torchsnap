# 22. Size the launcher window to its card and place the card in the work area of the screen under the cursor

Date: 2026-03-28

## Status

Accepted

## Context

What the user sees of the launcher is a card with the search field and the
results, and a mascot that stands on its top edge. The window around them is
transparent. It has to be larger than the card, as the card's shadow and
the mascot reach beyond it.

Such a window could simply fill the whole screen. But the system would then
keep graphics memory for every pixel of the screen, although the card covers
a small part of it.

The launcher opens on the screen that holds the cursor. A part of that
screen can belong to a menu bar, a panel or a dock. What remains is the work
area.

## Decision

**The window is as large as its content needs.** It holds the tallest card
that can appear, with room for the shadow at the sides and below. Above the
card is room for the mascot, and for the snow that can lie on its head in
winter (ADR 170). The window keeps its size while it is open. Below a card
with few results it is just transparent.

**The card stands a quarter down the work area.** Its top edge lies
a quarter of the work area's height below the top of the work area, and the
window is centred from left to right.

**A low work area limits the card.** Three rules apply there, in this order:

- The card starts low enough that the room for the mascot fits above it.
- The card ends at least 16 points above the lower edge of the work area.
  When it would be taller, it shows fewer results and the user scrolls.
- When even the smallest card does not fit this way, the window moves up.
  The mascot can then reach out of the work area, but the card's top edge
  never does.

On macOS and on Linux with X11, Torchsnap places the window itself. With
Wayland the desktop decides where it opens (ADR 158).

## Consequences

- The card does not stand a quarter down the whole screen. With a menu bar
  at the top, for example, it stands lower by three quarters of the bar's
  height.
- The room for the mascot is 197.9 points high. When a quarter of the work
  area is less than that, on a work area under about 792 points, the card
  starts lower than a quarter.
- The transparent part belongs to the window. A click there reaches the
  launcher and closes it, and not the app that is seen through it.
- The sizes are in `mod.rs` of `crates/torchsnap-app/src/windows/launcher/`,
  and the rules for the place are in `placement.rs` beside it.
