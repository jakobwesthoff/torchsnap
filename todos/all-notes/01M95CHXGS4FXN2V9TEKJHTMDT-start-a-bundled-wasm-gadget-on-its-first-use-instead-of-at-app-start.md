---
title: "Start a bundled WASM gadget on its first use instead of at app start"
kind: improvement
component: gadget-host
status: needs-discussion
origin: review
tags: [memory]
---
# Start a bundled WASM gadget on its first use instead of at app start

Every enabled WASM gadget is instantiated at app start and stays (ADR 0017 instantiates while enabled). Warm, the five that were bundled at the measurement cost about 15 MB together (22 MB with every gadget off, 37-39 MB with all on), most of it heap that their start leaves behind rather than live data (only about 2.2 MB of the 15 MB are live blocks; linear memories are 1.1-2.1 MB each).

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion and decision first (2026-12-06).

## Measurement

Measured on 2026-12-05 on an Apple M4 Pro with macOS 27.0.1, release build of `84e764b6`, as `phys_footprint`.

Warm, with one gadget on at a time, over 22 MB with every gadget off: calculator +7 MB, Emoji Picker +6, Open URL +4, Bangs +2, Awake +2. Each figure contains the fixed cost of the WASM runtime, so all five together cost about 15 MB and not 21. Live blocks grow only from 15.4 to 17.6 MB. About 10 MB are pages of the allocator without a live block.

The change was not built. The most it can save is the share of the gadgets nobody uses in a session. Measure that share again first: these figures are from the Winch compiler, while gadgets compile with Cranelift in a helper process today (ADR 0017, ADR 0063), and more gadgets are bundled.

## Downsides

- The first query that needs the gadget waits for its start (deserialize the cached component, instantiate, run the start function, open its SQLite): the first result of a session comes later.
- Gadgets with background work must stay eager or declare it: timers, event subscriptions, global shortcuts (awake, open-url and others), so the lifecycle gets a second mode.
- A start error shows up at first use instead of at app start, which changes how and when the user hears about a broken gadget.
- Unclear how much a gadget started late leaves behind once used; the saving may shrink to the gadgets nobody uses.

## If it is done

A prototype and the warm measurement first; then an ADR amending ADR 0017.
