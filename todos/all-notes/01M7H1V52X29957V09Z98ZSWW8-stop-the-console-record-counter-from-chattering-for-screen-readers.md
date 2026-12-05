---
title: "Stop the console record counter from chattering for screen readers"
kind: improvement
component: ui
impact: low
origin: review
tags: [accessibility, gpui-rewrite]
---
# Stop the console record counter from chattering for screen readers

The console counter ("shown of total, missed") is a `Role::Status` node (`crates/torchsnap-app/src/windows/console/`). While records arrive it changes with every batch, so a screen reader may announce it again and again.

## Problem

Read in the code, not heard with VoiceOver. A busy gadget changes the number several times a second.

## Suggested fix

Keep the status for filter changes and make the running count a plain label that does not announce, or announce only on a pause of the arriving records. Check with VoiceOver while a gadget logs in a loop.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
