---
title: "Let a section child reach the card edge with a full-bleed placement once one needs it"
kind: feature
component: ui
horizon: someday
origin: discussion
tags: [rendering, gpui-rewrite]
---
# Let a section child reach the card edge with a full-bleed placement once one needs it

Decided on 2026-12-01 (asqr round 121): `Section` (`crates/torchsnap-ui/src/layout/section.rs`) owns the content inset of its children, so rows, notes, statistics and view items stop carrying their own padding and the settings page writes no spacing numbers. That landed in `dd23e57dc` (ADR 0053), which has no per-child override and no full-bleed placement. A child that must reach the card's edge, such as a list or a banner across the full width, would then need an explicit way out of that inset, for example `Section::full_bleed(child)`.

Jakob: build it only once a child needs it; until then this todo holds the idea.

## Revisit when

A section child has to span the card's full width (a list, a banner, a picture), or the section inset plan finds one that does today.
