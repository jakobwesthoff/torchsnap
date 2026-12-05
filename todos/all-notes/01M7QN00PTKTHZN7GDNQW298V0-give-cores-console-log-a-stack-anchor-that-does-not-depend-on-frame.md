---
title: "Give core's console log a stack anchor that does not depend on frame positions"
kind: improvement
component: backend
impact: low
origin: review
tags: [gpui-rewrite, logging, testing]
---
# Give core's console log a stack anchor that does not depend on frame positions

Found while fixing the console_log_stack e2e test (rw-covflake2, 2026-11-18). The file stack of a `console::Log` record skips its capture frames by name (`capture_stack`, `capture_for`, `capture_unbudgeted`, `capture_within`) and the frames of `console/log.rs` by path. A frame that the debug info names without a position (seen once for `capture_unbudgeted` in a workspace test build) can only be matched by name, and the `console/log.rs` frames have names too generic to mark (`write`, `write_to_file`, `fail`, `finish_at`).

## Problem

`crates/torchsnap-app/src/log.rs`, `MACHINERY` and `ANCHORS`: no runtime frame sits below core's console log capture, so there is no anchor for it, unlike the panic hook and the `log` crate path. If a `console/log.rs` frame loses its position, it would lead a file stack. Not observed; reasoned (2026-11-18).

## Suggested fix

Give `console::Log` one distinctively named, `#[inline(never)]` entry function that every record path goes through, and use its name as an anchor in `ANCHORS`. Pin it with a fixture whose frames carry no positions.
