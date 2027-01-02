---
title: "Check with VoiceOver whether the console record counter announces"
kind: chore
component: ui
impact: low
origin: review
tags: [accessibility, gpui-rewrite]
---
# Check with VoiceOver whether the console record counter announces

The console counter ("shown of total, missed") is a `Role::Status` node (`crates/torchsnap-app/src/windows/console/`) whose label changes with every batch of records. The suspicion was that a screen reader announces it again and again while a gadget logs in a loop. Reading the code does not support it: nothing in Torchsnap or in the pinned GPUI sets `value` or `live` on a node, and `accesskit_macos-0.26.3` announces a change only for a node with a value and `live != Live::Off` (`src/event.rs` lines 236 and 299). So the counter probably does not announce at all today. That holds on 2026-12-05 for the counter itself (`counter_accessible` in `view.rs` builds a labelled `Role::Status` with no value and no live flag), although `torchsnap-ui` has since gained live regions (`Accessible::announcement` and `Accessible::live` in `crates/torchsnap-ui/src/a11y.rs`, commit `83c7ef964`), which write `value` and `Live::Polite` onto the node.

## What to check

With VoiceOver on, open the console and let a gadget log in a loop. Note whether the counter is announced on a change, and whether it is read when the cursor reaches it.

## Decision it leads to

- Silent, as the code suggests: nothing to fix for chatter. If a filter change should announce the new count, use `Accessible::announcement` (it sets `value` and `live`, which GPUI has no setter for); announce on filter changes and on a pause of the arriving records, not on every batch.
- Chatty: make the running count a plain label (`Role::Label`) and keep a status for filter changes only.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
