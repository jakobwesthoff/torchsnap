---
title: "Consider a shimmer animation for placeholders"
kind: improvement
component: ui
origin: discussion
horizon: someday
tags: [gpui-rewrite]
---
# Consider a shimmer animation for placeholders

The placeholders of gadget UI 0.12 pulse: they are `div`s with the
`placeholder` fill inside an `animate` with `pulse`
(`gadgets/ui-kit/src/components/feedback.rs`), as rounds 5 and 6 of the
primitives design decided: no loading primitive, only `animate` with
`pulse`, `slide` and `spin`. The host's loading states before the switch
drew a shimmer instead: a light band that sweeps across all shapes of a
placeholder, each shape clipping it at its own offset, so the band never
crosses the plain space between them (period 1400 ms, highlight `text`
(the colour role) at 0.10, band 0.4 of the box; no band under Reduce
Motion). That code, `crates/torchsnap-ui/src/loading/shimmer.rs`, was
removed in `5d59cc217`; `git show 5d59cc217^:crates/torchsnap-ui/src/loading/shimmer.rs`
reads it.

`animate` cannot draw that: it changes one child, and the band needs the
host to lay one sweep over a whole subtree.

## Scope

- An `Animation::Shimmer` that the renderer draws over its child's
  subtree, with the band clipped to each filled shape, standing still
  under Reduce Motion.
- The placeholder components use it instead of `pulse`.

## Revisit when

The pulse does not look good enough, or there is time and wish for the
nicer look (Jakob, round 39, 2026-11-27).
