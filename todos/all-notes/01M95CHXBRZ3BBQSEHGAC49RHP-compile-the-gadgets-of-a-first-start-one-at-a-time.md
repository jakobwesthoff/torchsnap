---
title: "Compile the gadgets of a first start one at a time"
kind: improvement
component: gadget-host
status: needs-discussion
origin: review
tags: [memory, performance]
---
# Compile the gadgets of a first start one at a time

On a first start (and after every update that changes the engine or a gadget) the five bundled WASM gadgets compile in parallel with Winch, because each slot starts on its own blocking thread. The parallel compile wave leaves 25-30 MB of small heap and a 20 MB large block behind, which macOS takes back only over the next minute.

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion with Jakob first (Jakob, 2026-12-06).

## Measurement

Measured on 2026-12-05 on the Mac (Apple M4 Pro, macOS 27.0.1, release build of 84e764b6), `phys_footprint`; the whole investigation, its scripts and raw numbers are in the lead logbook `/home/jakob/playground/2026_11_25_torchsnap-rewrite-linux/design/memory-2026-12-05/` (`report.md`, `notes-optimize.md`, `notes-attribution.md`). The prototype commits named below sit on the local branch `memopt` in the Mac worktree `~/Development/github/jakobwesthoff/torchsnap-memopt`, cumulative and not production code.

Prototype cf1d16f31 holds a static mutex in `first_acquire` while a component compiles (`crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs`). Cold idle at 10 s fell by about 10 MB (on top of the icon-pool change: 87 to 76 MB median), at 60 s by 5 to 20 MB, with a large spread; warm starts are unchanged (they load the compile cache). The 20 MB Malloc Large block stayed in all runs, so it is one allocation, not the sum of the parallel compiles.

## Downsides

- The first start (and the first start after an update) takes longer: the compile times add up instead of overlapping, and the last gadget answers later.
- The saving is small and noisy and only lasts until macOS reclaims the heap by itself (about a minute).
- A semaphore with two permits is the middle ground; its value needs measuring too.

## If it is done

A test that two concurrent first acquires still both produce a cache file, and the measurement above repeated cold and warm.
