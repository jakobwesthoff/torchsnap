# 78. Let it snow in the launcher as an ornament of its own

Date: 2026-12-26

## Status

Accepted

Amends [11. Size the launcher window to its card and place the card in the work area of the screen under the cursor](0011-size-the-launcher-window-to-its-card-and-place-the-card-in-the-work-area-of-the-screen-under-the-cursor.md)

Amended by [80. Let the falling snow end below the card](0080-let-the-falling-snow-end-below-the-card.md): the flakes end 120 points below the card, not at the window's lower side.

Amended by [82. Let a window show something before it fades out](0082-let-a-window-show-something-before-it-fades-out.md): full snow slides off when the launcher closes, if its switch in Settings is on, and no longer at the next opening.

Amended by [83. Let it snow for two months](0083-let-it-snow-for-two-months.md): it snows for two months, in December and January, or in June and July in the south.

## Context

During winter it shall snow in the launcher: flakes around the card, and snow
that settles on the card and on Snappy. The snow is an ornament. It must
not get in the way of the launcher's own code, and it needs the window drawn
many times a second.

## Decision

The snow lives in one folder, `windows/launcher/snow/`. The launcher calls
`begin` when its window opens and paints the layers it gets back between its
own elements. The snow knows Snappy only as a picture with a place to stand,
so any figure works, and the card by its width and corner radius.

It snows from December to February, in the southern hemisphere from June to
August. The time zone tells the hemisphere, by the table in `crate::services::location`
that the seasonal mascots use as well. An unknown place counts as north. A
switch in Settings under Appearance, on by default, turns it off. With Reduce
Motion it never snows.

Each opening adds one of twelve pieces, and so do every five seconds the
launcher stays open. Full snow stays as it is while the launcher is open. The
next opening shows it slide off and starts anew. The count is kept in memory
only.

Lying snow is painted into pictures on the main thread, before the window
opens and once for each further piece, from the outline in Snappy's pixels and Perlin noise. Where a
flake or a piece of sliding snow is follows from the time since the opening
and, for flakes, a seed of that opening. `pace.rs` draws the window again 30
times a second on the display's own frames. It is the only place that knows a frame rate.

The window has 16 points more room above the mascot, all year, so that snow
fits on a figure that fills its picture.

## Consequences

- While it snows, an open launcher draws all the time, not only when
  something changes.
- An opening in winter takes longer by the time the pictures need, a few
  milliseconds each.
- In an open launcher the frame that starts a further piece takes a few
  milliseconds longer.
- The switch and a change of season show at the next opening, not in an open
  launcher.
- A mascot replaced while the launcher is open takes the snow with it until
  the next opening.
- On a screen of another scale the lying snow is a little blurred until the
  next opening.
- On a work area lower than about 792 points the card sits up to 16 points
  lower, and a small screen may show one row less.
