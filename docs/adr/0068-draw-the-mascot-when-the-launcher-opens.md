# 68. Draw the mascot when the launcher opens

Date: 2026-09-29

## Status

Accepted

## Context

The launcher shows Torchsnap's mascot in another costume at each opening,
unless the user turned that off. To draw a mascot means two things here:
picking one at random, and decoding its picture, which turns the file into
pixels. Some costumes belong to an occasion, such as a full-moon night or
Christmas, so the time of the draw decides which ones may come up (ADR 70).

The draw could happen ahead of time, when the launcher closes, so that the
next mascot is ready. But nobody knows when the next opening comes. A
launcher that is closed in the afternoon of a full-moon day and opened after
dark would show a mascot that was picked for the day. The next opening can
also be on another screen with another scale, which needs the picture in
another size.

Decoding takes little time. For the largest size, 384 pixels, it took 3.0 ms
in the median and at most 4.6 ms over all pictures, on a Mac with an M4 Pro.

## Decision

The launcher draws its mascot each time it opens, before its window shows
the first frame. It decodes the picture right there and lets the opening
wait for it, in the size that fits the screen it opens on. Nothing is drawn
when Torchsnap starts or while the launcher is hidden.

**The window owns the decoded picture.** However the window goes away, the
picture goes with it, and a hidden launcher holds none. Only the list of
costumes shown lately outlives the window, as the next draw avoids them
(ADR 70).

**Every opening draws anew.** This also holds when the user opens the
launcher again while it still fades out, since a new window then replaces
the old one.

**A changed mascot setting applies to the open launcher at once.** While the
launcher is hidden nothing has to be done, as the next opening reads the
settings.

These ways were rejected:

- Decoding in the background while the launcher opens. The launcher would
  appear without its mascot, which would then pop in.
- Drawing ahead of time and checking the occasions again at the opening.
  This needs a second way to draw beside the first, and the mascot could
  still change before the user's eyes.
- Keeping the picture outside the window and releasing it after the
  fade-out. A window can go away in other ways too, and the picture would
  then stay in memory.

## Consequences

- Each opening of the launcher takes a few milliseconds longer. An opening
  that picks a costume at random writes the time of the decoding to the
  developer console, as the field `decode`.
