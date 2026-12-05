# 91. Draw and decode the launcher mascot when it opens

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

The launcher window draws its mascot and decodes it on the calling thread
when it is built, before its first frame, at the scale of the screen it
opens on. Without a screen the scale is 2. The time of opening decides
the occasions. Nothing is drawn at start.

The window owns the decoded image and drops it with itself, whichever way
it goes away: the fade-out, a forced close, a refused native show, GPUI
closing it. `LauncherSession` holds only the characters shown recently.
When the window is released, the character of its mascot is recorded in
the recent list if the variant was drawn with `randomMascots` on. A hidden
launcher holds no decoded mascot.

Every way of opening the launcher (hotkey, tray menu, control channel,
second launch) goes through the window registry, which calls
`WindowSpec::before_open` and builds the window. A launcher that fades
out and is shown again keeps its window and its mascot, reconciled with
the current settings: a changed setting applies, and a screen of another
scale decodes the same variant again.

Changes of `mascotMode`, `randomMascots` and `showNsfwMascots` apply at
once to the open launcher and decode on the calling thread. A mascot that
such a change replaces by a draw, or removes, was on screen and is
recorded first. While the launcher is hidden they change nothing, because
the next show reads the settings.

The draw's debug record carries `decode_ms`, the decode time in
milliseconds, so the cost shows in the developer console.

Rejected:

- Decoding in the background when the launcher shows: the launcher would
  open without its mascot and the mascot would pop in.
- Keeping the pre-draw and checking the occasions again at show: it needs
  a second path next to the pre-draw and the scale check, and the draw
  can still change in front of the user.
- Holding the image in the session and releasing it through a call at the
  end of the fade: every other way the window goes away leaves the image
  held.
- Leaving it as it was.

## Consequences

An occasion matches the time the launcher opens. The todo to re-check the
occasions while the launcher is hidden is not needed and is gone.

One path replaces the pre-draw, the background decode and the scale
check. Opening the launcher takes the decode time (a few milliseconds)
before the window appears.

The hidden launcher holds no decoded image, which lowers its memory while
hidden.
