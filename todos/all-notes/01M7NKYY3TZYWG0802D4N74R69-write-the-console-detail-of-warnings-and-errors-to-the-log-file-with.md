---
title: "Write the console detail of warnings and errors to the log file with larger compressed rotation"
kind: improvement
component: backend
origin: request
tags: [gpui-rewrite, logging]
---
# Write the console detail of warnings and errors to the log file with larger compressed rotation

Jakob decided on 2026-11-17 (asqr 01M7NJVMB9SR5XDDDCW4DW33C9 and 01M7NKJ0WGGPG12432YHM6CM4G) that the release log file `~/Library/Logs/Torchsnap/torchsnap.log` represents what the developer console shows, instead of the reduced line ADR 0091 and 0101 define today: "ich denke ich will das wir dort alles repräsentieren".

## Decided

- Levels stay warn and error by default (the threshold becomes a setting, see the Developer page todo). Records of those levels carry into the file what the console shows: fields, durations and attached details such as stack traces (the attached-details shape comes with the diagnostics work of round 3, ADR 0109).
- The `query` of a search and the `command` of a command stay out: the file shows `query=<hidden>` and `command=<hidden>`, so a reader sees that a value was there. A separate todo revisits that.
- Size: rotate at 5 MB, keep at most 10 files, the older ones gzip-compressed. flate2 is already in `Cargo.lock` (MIT OR Apache-2.0); check the licence of the version that lands.
- The per-gadget rate limit of ADR 0101 stays, so a looping gadget cannot rotate the host's records out; its numbers grow with the new size.
- ADR 0091 and 0101 exist only on gpui-rewrite, so they are rewritten in place (run rule of 2026-11-17).

## Order

Builds on the diagnostics work merged as e39aa3f0 (ADRs 0108, 0109), which decides what reaches the file.

## Tests

A warn record with fields and a trace appears in the file with both; a search query appears as `query=<hidden>`; a sixth MB rotates and the previous file is gzip-compressed; an eleventh file is removed; a looping gadget is cut by its limit while host records survive.
