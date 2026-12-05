---
title: "Make the launcher footer error reachable for keyboard users"
kind: improvement
component: ui
impact: low
origin: review
tags: [accessibility, gpui-rewrite]
---
# Make the launcher footer error reachable for keyboard users

A failed action shows its message in the launcher footer (`action_error` in `crates/torchsnap-app/src/windows/launcher/mod.rs`). The line carries its full message as its label, but it is not focusable, and a tooltip with the whole message appears on hover only.

## Problem

Keyboard users never get the tooltip text. `TooltipButton` already shows its tooltip on keyboard focus and sets the text as description (commit 2be68f67); the footer error does not use it. Focus must stay in the query field, so a focusable footer line would add a tab stop to a window that has none on purpose.

## Suggested fix

Decide how the whole message is read: announce it once through the status node when the error appears, or add a key in the launcher context that shows it in full. Check that a status node does not repeat what the label says.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
