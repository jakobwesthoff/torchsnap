---
title: "Run and check on the Mac what the work on Linux left for it"
kind: chore
component: project
status: blocked
origin: request
tags: [macos, testing, gpui-rewrite]
---
# Run and check on the Mac what the work on Linux left for it

Since 2026-11-25 the rewrite is built and tested on a Linux machine. Jakob
asked (2026-11-27) that everything that has to be done on the Mac later be
collected in one place, so nothing gets lost until he gives access to the
Mac again. Add to this list whenever Linux work leaves something for the
Mac; the savings in build time and disk writes to carry over have their
own list in the related todo.

## On the Mac

- The macOS gates (`just fullcycle`) over every commit made on Linux. The
  Linux gates ran on them; the macOS ones have not since the move.
- `just test-tools`: the tool tests that need macOS are skipped on Linux,
  among them the release recipe tests that phase 0 of the gadget UI plan
  changed (`92ae5ae3`); they ran only on Linux, where they skip.
- The macOS references of the `Primitives` screenshot stories
  (`crates/torchsnap-ui/tests/visual/stories/primitives.rs`), which only
  have Linux references: `just test-visual-update`, look at the twelve
  new PNGs, commit them. Until then `just test-visual` fails on the Mac.
- The corners of a filled `div` with a light border and a radius: on
  Linux the fill shows past the border at the rounded corners, clearest
  in `primitives-tones-and-fills-light` (the accent box). Check whether
  the macOS rendering does the same, which says whether the cause is
  GPUI's quad drawing or the Linux renderer.

## Done when

- Every item above is done on the Mac and its result recorded here or in
  the todo it belongs to.

## Relations

- Blocked by: access to the Mac
- Relates to: [Carry the build and gate savings found on the Linux machine over to the Mac](01M8AF42Z9NQCB0A08BPD0290C-carry-the-build-and-gate-savings-found-on-the-linux-machine-over-to-the.md)
