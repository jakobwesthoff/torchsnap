---
title: "Switching a gadget off and on quickly cuts the start the user wanted"
kind: bug
component: gadget-host
impact: low
horizon: next
origin: review
tags: [gpui-rewrite, concurrency]
---
# Switching a gadget off and on quickly cuts the start the user wanted

Found in the R3 diff review of 2026-11-20 (reviewer B's closing notes, noted as B-note2 in the review ledger). `GadgetSlot::submit` in `crates/torchsnap-core/src/gadget_host.rs` calls `abort_start` for an `Enabled(false)` before it waits for the lifecycle lock. The coalescing dispatcher may then fold that `false` with a following `true` into `true`, so the start the user wanted is cut. The gadget shows a short failure card and starts again on the next switch.

## Problem

Read in the code, not reproduced (2026-11-20). The window is a few instructions wide, so no deterministic test exists for the race itself.

## Suggested fix

Enqueue first, then abort the start only when no newer `Enabled(true)` is pending, which needs a `pending(key)` peek on `CoalescingDispatcher`. A unit test pins the peek and the decision with a dispatcher whose queue is set up by hand.

## Decisions

- 2026-11-20, Jakob: file it and implement it in the running GPUI rewrite round.
