---
title: "Clean native catalog titles before matching their highlights"
kind: bug
component: backend
impact: low
origin: implementation
tags: [gpui-rewrite]
---
# Clean native catalog titles before matching their highlights

Found on 2026-11-28 while drawing the launcher's inline view as the kit card (`1e2a964f`). Titles of native catalogs, such as the app launcher's app names, reach the result rows uncleaned, while the rows draw them through `Line::sanitized`. A title holding an invisible or bidi control character before a match would therefore show its highlight shifted. Read in the code, not reproduced.

## Problem

Gadget rows and catalogs are cleaned on the host: `gadgets/gadget-ui-host/src/rows.rs` (`Walker::line`) runs `clean_text` and the line cut, so `Line::sanitized` leaves those titles unchanged. Native catalogs skip that: `crates/torchsnap-builtin-gadgets/src/app_launcher.rs` passes the app name raw, and `crates/torchsnap-gadget-host/src/lib.rs` (around line 2439) computes `title_positions` on that raw title. The kit's `list_entry` then cleans the title, which removes characters the positions count.

## Impact

A wrong highlight on an app whose name carries such a character. Rare, cosmetic.

## Suggested fix

Clean native catalog titles with the same `clean_text` before matching, so the positions are computed on the text that is drawn. Test: a title with a zero-width or bidi character before the match highlights the matched letters.
