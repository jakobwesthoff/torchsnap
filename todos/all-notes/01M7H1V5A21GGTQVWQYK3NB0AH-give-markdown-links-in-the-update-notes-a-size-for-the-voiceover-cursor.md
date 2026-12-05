---
title: "Give markdown links in the update notes a size for the VoiceOver cursor"
kind: improvement
component: ui
impact: low
origin: review
tags: [accessibility, gpui-rewrite]
---
# Give markdown links in the update notes a size for the VoiceOver cursor

Each link of the markdown view that shows the release notes is a focusable `Role::Link` in reading order, and Enter or Space opens it (`crates/torchsnap-ui/src/markdown/view.rs`, commit 43c721c7). Two limits remain.

## Problem

- The link node has no size, so the VoiceOver cursor box is not drawn on the link text.
- Focusing a link scrolls its paragraph into view at the paragraph's top, not the link.

## Suggested fix

Give the node the bounds of the link's text range from the shaped paragraph, and scroll to the link's line.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
