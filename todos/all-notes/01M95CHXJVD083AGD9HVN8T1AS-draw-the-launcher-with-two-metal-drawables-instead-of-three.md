---
title: "Draw the launcher with two Metal drawables instead of three"
kind: improvement
component: ui
status: needs-discussion
origin: review
tags: [memory, rendering]
---
# Draw the launcher with two Metal drawables instead of three

GPUI sets `maximumDrawableCount` 3 on every window's CAMetalLayer (`gpui_platform_apple` 0.3.0, `src/metal_renderer.rs`). The launcher's drawables are 1616 x 1592 px at scale 2, about 10 MB each, so the open launcher holds about 30 MB of IOSurface for them.

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion and decision first (2026-12-06).

## Measurement

Measured on 2026-12-05 on an Apple M4 Pro with macOS 27.0.1, release build of `84e764b6`, as `phys_footprint`.

With a patched GPUI that asks for two drawables, the open launcher took 190 instead of 201 MB. With one drawable the process aborts. One drawable is 1616 x 1592 pixels of 4 bytes, 10.3 MB.

The larger part is a pool of 114 MB that the GPU driver creates with the first command buffer. Drawables of half or a quarter of the size did not change it. It counts only while the window keeps drawing.

## Downsides

- Needs a change in GPUI: a fork or patch of the GPUI 0.3.0 crates, or an upstream option, to carry through every GPUI update.
- Fewer drawables can stall the render loop when the GPU is behind (the app waits for a free drawable), which shows as dropped or late frames, for example during the fade or fast typing.
- Saves about 10 MB only while the launcher is open; the memory is freed on close anyway.

## If it is done

Ask upstream for a per-window drawable count first; measure frame times with two drawables on a loaded machine.
