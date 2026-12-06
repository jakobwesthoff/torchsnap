---
title: "Draw the launcher with two Metal drawables instead of three"
kind: improvement
component: ui
status: needs-discussion
origin: review
tags: [memory, rendering]
---
# Draw the launcher with two Metal drawables instead of three

GPUI sets `maximumDrawableCount` 3 on every window's CAMetalLayer (`gpui_apple` `metal_renderer.rs`, about line 195 at the pinned zed 2ef6b6b4). The launcher's drawables are 1616 x 1592 px at scale 2, about 10 MB each, so the open launcher holds about 30 MB of IOSurface for them.

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion with Jakob first (Jakob, 2026-12-06).

## Measurement

Measured on 2026-12-05 on the Mac (Apple M4 Pro, macOS 27.0.1, release build of 84e764b6), `phys_footprint`; the whole investigation, its scripts and raw numbers are in the lead logbook `/home/jakob/playground/2026_11_25_torchsnap-rewrite-linux/design/memory-2026-12-05/` (`report.md`, `notes-optimize.md`, `notes-attribution.md`). The prototype commits named below sit on the local branch `memopt` in the Mac worktree `~/Development/github/jakobwesthoff/torchsnap-memopt`, cumulative and not production code.

With an env-gated patch of a vendored zed copy (`TS_DRAWABLES=2`), the open launcher measured 190 instead of 201 MB; one drawable aborts the process. The bigger part of the open launcher's memory is the GPU driver's pool (114 MB), which does not depend on the drawable count or size.

## Downsides

- Needs a change in GPUI: a fork or patch of the pinned zed, or an upstream option, to carry through every GPUI update.
- Fewer drawables can stall the render loop when the GPU is behind (the app waits for a free drawable), which shows as dropped or late frames, for example during the fade or fast typing.
- Saves about 10 MB only while the launcher is open; the memory is freed on close anyway.

## If it is done

Ask upstream for a per-window drawable count first; measure frame times with two drawables on a loaded machine.
