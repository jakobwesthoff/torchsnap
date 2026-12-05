---
title: "File stacks of console::Log records start with the collector's own frames"
kind: bug
component: backend
impact: low
origin: review
tags: [gpui-rewrite, logging]
---
# File stacks of console::Log records start with the collector's own frames

Found by the rw-covstack plan review (2026-11-18). A warning or error recorded through core's `console::Log` captures its stack inside the collector, and the log file's stack for that record starts with those capture frames instead of the code that logged.

## Problem

`crates/torchsnap-core/src/console/log.rs` (the record path around line 85, and line 155) calls `Collector::capture_stack` (`console/collector.rs`, around line 507). The leading-frame trimming in `crates/torchsnap-app/src/log.rs` (`file_stack` with its machinery markers and the anchor frames from rw-covstack) knows the panic hook and the `log` crate's entry frames, but no anchor or marker covers `console::Log` and the collector, so their frames stay at the top in every path form. Read in the code by the reviewer, not reproduced (2026-11-18).

## Impact

A logged warning or error from core code shows a few lines of logging machinery before the frame that matters.

## Suggested fix

Give the `console::Log` capture path an anchor or machinery entry in the same scheme `file_stack` uses, and pin it with a stack test that starts at the logging call site.
