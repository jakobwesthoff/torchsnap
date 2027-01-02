# 170. Let it snow in the launcher as an ornament of its own

Date: 2026-12-26

## Status

Accepted

## Context

In winter it snows in the launcher. Flakes fall around the card, which holds
the search field and the results, and snow settles on the card and on
Snappy, the mascot that stands on it.

The snow is only an ornament, but it reaches into much of the launcher. It
needs the shape of the mascot and the size of the card. It needs the window
drawn many times a second. And when a thick cover slides off at the end,
closing has to wait for it. None of this must get in the way of the
launcher's own code.

## Decision

The snow lives in a folder of its own, `windows/launcher/snow/` in
`crates/torchsnap-app/src/`. The launcher asks it for the snow when its
window opens, and paints the layers it gets between its own elements. The
snow knows the mascot only as a picture with a place to stand, so any figure
works.

**It snows for two months,** in December and January, and south of the
equator in June and July. The time zone of the system tells where the user
is. An unknown place counts as north. The snow is on by default, and the
user can turn it off in the settings under Appearance. It never snows when
the system is set to reduce motion.

**The snow grows with use.** Each opening of the launcher adds one of twelve
pieces, and so do every five seconds it stays open. With twelve the cover is
full, and the next opening starts anew. The count is kept in memory only.

**Full snow slides off only when the user wants that.** The slide takes 0.6
seconds and delays the closing by as much (ADR 171). It is fun to look at,
but in daily use the wait is annoying after each command that closes the
launcher. So it is off by default and has a switch of its own, which says
that it delays closing.

**Falling snow ends 120 points below the card.** The window is always as
tall as its tallest card needs (ADR 22). Without this edge it would snow far
down the screen below a bare search field. When the card shrinks, the edge
moves at once, and the flakes below it fade where they are, as fast as they
would have at the edge. An edge that glides to its new place looked
unnatural, as it swept up through the flakes.

**Drawing is kept cheap.** Lying snow is painted into pictures once, before
the window opens and again for each further piece. The place of a flake
follows from the time and a random number of that opening. The window is
drawn 30 times a second, and only `pace.rs` knows that rate.

## Consequences

- While it snows, an open launcher draws all the time, and not only when
  something changes.
- Painting the pictures takes a few milliseconds each. An opening in winter
  takes longer by that time, and so does the frame in which a further piece
  starts.
- The switch for the snow and a change of season show at the next opening.
- The launcher window has 16 points more room above the mascot all year, so
  that snow fits on its head (ADR 22).
- When the mascot is replaced while the launcher is open, the snow goes with
  it. It snows again at the next opening.
- On a screen with another scale than the one the lying snow was painted
  for, it is a little blurred until the next opening.
