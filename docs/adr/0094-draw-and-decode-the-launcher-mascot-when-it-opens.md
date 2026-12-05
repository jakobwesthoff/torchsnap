# 94. Draw and decode the launcher mascot when it opens

Date: 2026-11-16

## Status

Accepted

Amends [59. Pick the mascot by character in two layers](0059-pick-the-mascot-by-character-in-two-layers.md) (when the draw happens)

## Context

ADR 0059 draws the next mascot when the launcher is dismissed, so its
image is decoded before the next show. The occasion conditions are
evaluated at that moment. A launcher that stays hidden across an
occasion's edge (dusk on a full-moon day, midnight into December 20)
shows a draw from the other side on its first launch after the edge. The
pre-draw also decodes for the screen under the cursor and needs a second
check, with a decode on the spot, when the window is placed on a screen
of another scale.

A decode of the largest file (384 px) took at most 4.6 ms and 3.0 ms on
the median over all 626 variants on an M4 Pro.

## Decision

The launcher draws its mascot and decodes it on the calling thread when
it opens, before the window opens, at the scale of the screen it opens
on. Without a screen the scale is 2. The time of opening decides the
occasions.

Every hide, the dismiss and the control channel's `hide`, records the
shown character in the recent list as before and drops the image. A
hidden launcher holds no decoded mascot, and a show after `hide` draws
anew like any show. Nothing is drawn at start.

Changes of `mascotMode`, `randomMascots` and `showNsfwMascots` apply at
once while the launcher is open, as before, and decode on the calling
thread at the scale of the show. While the launcher is hidden they change
nothing, because the next show reads the settings.

The draw's debug record carries `decode_ms`, the decode time in
milliseconds, so the cost shows in the developer console.

Rejected:

- Decoding in the background when the launcher shows: the launcher would
  open without its mascot and the mascot would pop in.
- Keeping the pre-draw and checking the occasions again at show: it needs
  a second path next to the pre-draw and the scale check, and the draw
  can still change in front of the user.
- Leaving it as it was.

## Consequences

An occasion matches the time the launcher opens. The todo to re-check the
occasions while the launcher is hidden is not needed and is gone.

One path replaces the pre-draw, the background decode and the scale
check. Opening the launcher takes the decode time (a few milliseconds)
before the window appears.

The hidden launcher holds no decoded image, which lowers its memory while
hidden.
