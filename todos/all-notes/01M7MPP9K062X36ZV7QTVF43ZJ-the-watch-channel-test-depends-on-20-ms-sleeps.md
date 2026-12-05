---
title: "The watch-channel test depends on 20 ms sleeps"
kind: bug
component: backend
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, testing]
---
# The watch-channel test depends on 20 ms sleeps

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S4-5, at `542da996`). A test asserts an exact sequence from a `watch` channel, which keeps only the latest value, and relies on 20 ms sleeps between sends to see every value.

## Problem

`crates/torchsnap-app/tests/async_channels.rs` (around lines 20-50): the sender thread sleeps 20 ms before each of three sends; the test asserts `vec![1, 2, 3]`. Its own comment says a slow task may skip some. On a loaded machine (agents build in parallel with `CARGO_BUILD_JOBS=4` on one box) two sends can coalesce, the receiver sees `[1, 3]` and the test fails without a code change. A hypothesis; not reproduced under load (2026-11-17).

## Suggested fix

Pin the property that matters (a value sent from a foreign thread wakes the GPUI foreground task, the last value wins): assert the observed values are strictly ascending and end in 3, or hand-shake each value over a second channel instead of sleeping.

## Test

The test itself; loop it under CPU load to confirm it holds.
