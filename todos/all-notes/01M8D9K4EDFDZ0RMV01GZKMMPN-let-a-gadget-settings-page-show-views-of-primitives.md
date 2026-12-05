---
title: "Let a gadget settings page show views of primitives"
kind: feature
component: gadget-host
horizon: someday
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Let a gadget settings page show views of primitives

A gadget's settings page is data (ADR 77): sections of items of nine
types, drawn by the host. Decided with Jakob on 2026-11-27: the page stays
data and gets an item type `view` that shows a tree of primitives at any
place on it, with actionables for buttons. Not part of the first pass of
the gadget UI conversion; it comes after it.

## Goal

A gadget can show its own content on its settings page, laid out with the
primitives of `docs/spec/gadget-ui.md`, beside the data items the host
draws. In the first pass only the `stats` item shows a tree of primitives,
for display (ADR 78).

## Open questions

- How a `view` item gets its tree: a call to the gadget per item, like
  `stats` today, or a settings session like a launcher view.
- Whether `input`, `slider` and the select component, planned after the
  conversion, are needed inside such items, or only actionables.
- How the actions of a `view` item reach the gadget: settings actions as
  today, or the commands of a view.

## Revisit when

The gadget UI conversion (`docs/spec/gadget-ui-plan.md`, phases 1 to 3)
is done.

## Relations

- Relates to: [Design the gadget UI as layout primitives in the host and components in the SDK](01M87RATD0ANT8TEDEW68ZENC4-design-the-gadget-ui-as-layout-primitives-in-the-host-and-components-in.md), which settled the direction
