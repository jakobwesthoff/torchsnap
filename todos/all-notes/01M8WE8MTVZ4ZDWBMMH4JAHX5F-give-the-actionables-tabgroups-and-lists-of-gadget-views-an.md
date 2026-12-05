---
title: "Give the actionables, tabgroups and lists of gadget views an accessibility role"
kind: bug
component: ui
origin: review
tags: [accessibility, gpui-rewrite]
---
# Give the actionables, tabgroups and lists of gadget views an accessibility role

The renderer of gadget view trees gives an accessibility role only to the overlay's dialog (`crates/torchsnap-ui/src/primitive/overlay.rs:96`) and to markdown links (`crates/torchsnap-ui/src/markdown/view.rs:175`, also roles for the document, lists and code blocks there). Actionables, tabgroups and lists get none. Found by the architecture review of the view keyboard focus on 2026-12-02 (logbook `design/keyboard-focus/review.md`, finding h); Jakob asked for this todo in asqr round 170.

## Problem

In the launcher, assistive technology hears a view's selection through the search field's active option (`crates/torchsnap-ui/src/text/text_field.rs`, around lines 317-340 and 1340-1354 on 2026-12-05, `option_node`, `set_active_option`). A Tab onto a group or a list moves the real focus from the field to a node without a role, so VoiceOver probably announces less after the Tab than before it. Read in the code, not checked with VoiceOver (needs the Mac).

## Suggested fix

Give each kind of stop the role that matches what it is: a button role for an actionable, a list or grid role for a collection with its selected item, a group role for a tabgroup. Real focus is the only source of the stop that counts, and the frame report holds every stop's focus handle, links included, read live; a role goes on the same element that carries the stop's handle and key context. Check the result with VoiceOver on the Mac (umbrella todo below).

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
