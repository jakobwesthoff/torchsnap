---
title: "Keep a gadget archive when the app stops between its backup rename and the marker write"
kind: bug
component: gadget-host
impact: low
origin: review
tags: [gpui-rewrite]
---
# Keep a gadget archive when the app stops between its backup rename and the marker write

Found in the sonnet diff review of smallfix2 (2026-11-21). Read in the code, not reproduced.

## Problem

`publish_replace` and `remove_user_gadget` in `crates/torchsnap-core/src/gadget_install/archive_ops.rs` first rename `<id>.torchsnap` to `.<id>.torchsnap.prev`, then write the pending marker. If the app stops (crash, power loss, kill) between the two steps, the next start finds a `.prev` without a marker, and `remove_stale_backups` deletes it. The gadget's archive is gone, with no record and no undo. This holds for loaded gadgets as well as for the unloaded ones smallfix2 made removable.

## Suggested fix

Write the marker first (or make the order crash-safe with a fsync between the steps), or keep a `.prev` without a marker until a start confirms the change instead of deleting it. Test by simulating a stop between the steps (a hook between rename and marker) and starting again.
