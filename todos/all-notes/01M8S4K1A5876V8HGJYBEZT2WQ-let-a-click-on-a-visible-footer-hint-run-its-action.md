---
title: "Let a click on a visible footer hint run its action"
kind: feature
component: ui
status: blocked
horizon: someday
origin: discussion
tags: [ux, gpui-rewrite]
---
# Let a click on a visible footer hint run its action

The one-line launcher footer (plan in the Linux logbook, `design/footer-hints/plan.md`, approved in asqr round 131 on 2026-12-01) gives every hint the action its key runs (`HintAction`, `HintItem.action` in `crates/torchsnap-ui/src/layout/hint_bar.rs`), and a click on a hidden hint in the "… N more" popover runs it. The hints shown in the bar itself stay plain text and do nothing on a click. With the action already on each hint, they could run it on a click too.

## Decided

Jakob, asqr round 131: not in the footer work; keep it as a todo for later.

## What it would take

- The hint elements in the bar get a pointer cursor, a hover look and an `on_click` that dispatches `HintItem.action`, like the rows of the hidden list; the hints without an action (the console's, the view link's primary hint) stay inert.
- Accessibility: each clickable hint becomes a `Role::Button` with its spoken label.
- Tests: a click runs the same action as the key, the launcher is not dismissed, no result row gets selected.

## Revisit when

The one-line footer has landed and Jakob wants the bar clickable.

## Relations

- Depends on: [Lay out the launcher footer hints without the awkward second line](01M8FAHTW7DMDRFP2GMQ4GF09K-lay-out-the-launcher-footer-hints-without-the-awkward-second-line.md)
