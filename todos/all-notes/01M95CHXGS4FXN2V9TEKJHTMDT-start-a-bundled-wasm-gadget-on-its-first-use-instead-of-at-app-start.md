---
title: "Start a bundled WASM gadget on its first use instead of at app start"
kind: improvement
component: gadget-host
status: needs-discussion
origin: review
tags: [memory]
---
# Start a bundled WASM gadget on its first use instead of at app start

Every enabled WASM gadget is instantiated at app start and stays (ADR 0017 instantiates while enabled). Warm, the five bundled ones cost about 15 MB together (22 MB with every gadget off, 37-39 MB with all on), most of it heap that their start leaves behind rather than live data (only about 2.2 MB of the 15 MB are live blocks; linear memories are 1.1-2.1 MB each).

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion with Jakob first (Jakob, 2026-12-06).

## Measurement

Measured on 2026-12-05 on the Mac (Apple M4 Pro, macOS 27.0.1, release build of 84e764b6), `phys_footprint`; the whole investigation, its scripts and raw numbers are in the lead logbook `/home/jakob/playground/2026_11_25_torchsnap-rewrite-linux/design/memory-2026-12-05/` (`report.md`, `notes-optimize.md`, `notes-attribution.md`). The prototype commits named below sit on the local branch `memopt` in the Mac worktree `~/Development/github/jakobwesthoff/torchsnap-memopt`, cumulative and not production code.

Not prototyped. The estimate of the saving is the measured warm WASM share (about 15 MB) for gadgets that are never used in a session, less what a later start leaves behind once used.

## Downsides

- The first query that needs the gadget waits for its start (deserialize the cached component, instantiate, run the start function, open its SQLite): the first result of a session comes later.
- Gadgets with background work must stay eager or declare it: timers, event subscriptions, global shortcuts (awake, open-url and others), so the lifecycle gets a second mode.
- A start error shows up at first use instead of at app start, which changes how and when the user hears about a broken gadget.
- Unclear how much a gadget started late leaves behind once used; the saving may shrink to the gadgets nobody uses.

## If it is done

A prototype and the warm measurement first; then an ADR amending ADR 0017.
