---
title: "Allow inputs inside a view item of a gadget settings page"
kind: feature
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Allow inputs inside a view item of a gadget settings page

A gadget settings page gets an item type `view` that shows a tree of
primitives through a settings session like a launcher view. Jakob decided
in asqr round 94 (2026-11-29) that its first version takes only
actionables, and that inputs inside such an item (`input`, `slider`, the
select component) come after it as this follow-up: "erst mal nur die
Actionables-Variante, und dann schauen wir weiter".

## What is open

- Which inputs a `view` item may hold, and how their values reach the
  gadget (the commands of the view, as for its actionables, or the
  settings store as the fixed input items do).
- How this sits beside the fixed input items of the page, so a settings
  page does not get two ways to show one text field.

## Relations

- Depends on: [Let a gadget settings page show views of primitives](01M8D9K4EDFDZ0RMV01GZKMMPN-let-a-gadget-settings-page-show-views-of-primitives.md)
