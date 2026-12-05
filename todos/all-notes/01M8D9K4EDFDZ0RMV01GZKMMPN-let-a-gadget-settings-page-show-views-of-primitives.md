---
title: "Let a gadget settings page show views of primitives"
kind: feature
component: gadget-host
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Let a gadget settings page show views of primitives

A gadget's settings page is data (ADR 77): sections of items of nine
types, drawn by the host. Decided with Jakob on 2026-11-27: the page stays
data and gets an item type `view` that shows a tree of primitives at any
place on it, with actionables for buttons. It was not part of the first pass of
the gadget UI conversion, which is done now.

## Goal

A gadget can show its own content on its settings page, laid out with the
primitives of `docs/spec/gadget-ui.md`, beside the data items the host
draws. In the first pass only the `stats` item shows a tree of primitives,
for display (ADR 78).

## Decisions

Jakob, asqr round 94 (2026-11-29):

- A `view` item gets its tree through a settings session like a launcher
  view (owner, tab stops, commands, pictures), not a call per item.
- First only actionables inside a `view` item. Inputs (`input`, `slider`,
  the select component) inside it are a follow-up todo, "and then we see".
- The actions of a `view` item reach the gadget as the commands of a
  view; the settings actions (ADR 118) stay for the fixed action items.
- Build it now ("jetzt umsetzen"), the actionables variant only.
