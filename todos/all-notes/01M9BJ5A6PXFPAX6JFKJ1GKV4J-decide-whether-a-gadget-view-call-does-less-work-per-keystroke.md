---
title: "Decide whether a gadget view call does less work per keystroke"
kind: improvement
component: gadget-host
status: needs-discussion
horizon: someday
origin: discussion
tags: [performance]
---
# Decide whether a gadget view call does less work per keystroke

Filed on 2026-12-08 after the Mac measurement of the Emoji Picker with
`ui::Matcher` (`00779c394` to `c197f2dc3`), at Jakob's request, in case
gadget views should get faster later. Jakob installed that build and found
it fast enough, so nothing here is planned. An option, not a plan.

## Context

On the Mac (release bundle `8ff70cb80`, isolated keystrokes, fresh
profile), the picker's gadget call takes 9 to 17 ms per key, and the text
change to the launcher's new tree 16 to 23 ms. Before the Matcher it was
77 to 84 ms and 80 to 86 ms.

That is 3 to 5 times what a warm benchmark loop measures for the same
work. The cause is not the Mac. A call that runs alone after the
user's pause is 3 to 5 times slower than the same call run back to back, on
the Mac and on Linux x86 alike. For `:k` under main's engine (WASM, Winch,
epoch interruption), the medians are:

| | Mac (arm64) | mother (Linux x86) |
|---|---|---|
| back to back | 2.34 ms | 4.37 ms |
| alone after 20 to 700 ms idle | 9.7 to 13.0 ms | 8.0 to 13.5 ms |

Native code shows the same effect. The mechanism (core clock ramp, cold
caches, waking on an efficiency core) is not pinned down. A call as long
as the old search (about 70 ms) did not show it, as it brings the cores up
to speed within itself.

Probes in a throw-away release build on the Mac broke an isolated `:k`
call (14.55 ms) down. Measured on 2026-12-08:

| part | ms |
|---|---|
| `rank` over about 1,900 entries | 7.5 |
| cutting the excerpt and encoding it as JSON (333 cells, 174 KB) | 5.0 |
| building the cells | 1.2 |
| frecency imports | 0.23 |
| lifting and lowering between host and gadget | 0.23 |
| host code around the call | 0.1 |

At `:` (no search) the tree alone costs about 8 ms. Measured and ruled
out as causes: the host side, waiting (the thread's CPU time equals its
wall time), thread QoS (user-interactive changed nothing) and App Nap.

Since each pause slows all of a call's work, only less work per call
helps.

## Options

1. **A smaller first excerpt**, about 100 cells instead of 333. Building,
   cutting and encoding the cells costs 3.4 to 8 ms of every cold call,
   including `:`, and the gain applies to every grid and list view.
   Expected gain about a third of that, not measured. Size: small to
   medium: a default in the SDK or host, plus checks that scrolling asks
   for more cells in time.
2. **Rank less per key** in the Emoji Picker: the word index (prototype
   measured at 7.3 ms for `:k` and 3.3 to 3.9 ms for longer queries, but
   14.3 ms at `:e` and 16.8 ms at `:`), or narrowing from the previous
   key's hits while the query only grows. Size: small to medium for the
   narrowing, medium for the index.
3. **Compile with Cranelift** instead of Winch: back to back 2.1 to 2.4
   times faster for this call on the Mac; the cold gain is not measured.
   ADR 0017 chose Winch for memory, so this needs a memory measurement
   with all gadgets and an ADR. Size: small in code.

## Sources

The rewrite logbook on mother,
`~/playground/2026_11_25_torchsnap-rewrite-linux/design/rank-redesign/`:
`mac-results.md` (the Mac tables), `mac-gap.md` and `mac-gap-data/` (the
warm and cold benches, the probe patch, raw data), `bench-matcher/` (the
benchmark harness).

## Revisit when

A gadget view feels sluggish while typing, a view with heavier cells or a
larger list arrives, or the Cranelift memory measurement shows that the
memory cost of option 3 is small.

## Relations

- Relates to: [Decide whether the Emoji Picker searches a word index instead of fuzzy](01M9B4XHRREHR4XTMN5NS7M2DQ-decide-whether-the-emoji-picker-searches-a-word-index-instead-of-fuzzy.md), option 2
