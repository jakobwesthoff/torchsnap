---
title: "Re-check the mascot's occasions while the launcher is hidden"
kind: improvement
component: ui
impact: low
origin: review
tags: [macos]
---
# Re-check the mascot's occasions while the launcher is hidden

Designed during the review of the per-character selection (ADR 0059) on 2026-09-30 and deferred by the user: the approach first needed validating on macOS. The GPUI launcher keeps the same behaviour, so the problem is unchanged.

## Problem

The next mascot is drawn when the launcher is dismissed, and once at start, so its image is already decoded when the launcher shows again (`crates/torchsnap-app/src/windows/launcher/mascot_lifecycle.rs`). The occasion conditions (full moon at night, New Year's Eve, Christmas, Halloween, Easter) are evaluated at that moment. If the launcher stays hidden across an occasion's edge (dusk on a full-moon day, Dec 31 20:00, midnight into Dec 20), the first launch after the edge shows a draw from the other side. With the shares of ADR 0059 (FullMoon and NewYear 90%) that is visible: the first launch of a full-moon evening usually shows no full-moon costume.

## Idea (not designed for GPUI)

- While the launcher is hidden, the app evaluates the set of condition names that hold now every 60 s and compares it with the conditions of the current draw record. Only when they differ does it draw again, from the same recent list and without recording anything in it, and prepare the image in the background as the dismiss draw does.
- The launcher window exists only while it is shown (ADR 0074), so the timer belongs to the app, not to a window. The interval runs only while hidden, so the mascot never changes in front of the user.
- Tests with a fake clock: no re-draw while the set is unchanged, exactly one when it changes, none while visible.
- Cost: a few date and moon calculations per minute; a re-draw only at an edge.

## Open

- Whether the timer is needed at all: the draw could instead be repeated at show time if the prepared image can be decoded in time. The dismiss draw exists so that no decode happens while the window opens.
- Whether a timer that wakes the app every minute while hidden costs measurable energy or memory (the memory baseline of the launcher show/hide cycles is a separate todo).

## Alternatives considered

- **One timeout to the exact next edge.** The edges depend on sunset times and on how the moon distance is rounded; much more code for gaining less than a minute.
- **Nothing** (the current behaviour): accepted until this is decided.
