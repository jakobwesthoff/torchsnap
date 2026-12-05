---
title: "A disable misses the idle wait of a looping direct search under full test load"
kind: bug
component: gadget-host
origin: implementation
tags: [concurrency, testing, linux]
---
# A disable misses the idle wait of a looping direct search under full test load

`bridge::tests::a_disable_cuts_a_looping_direct_search_once_the_idle_wait_is_over` in `crates/torchsnap-gadget-runtime/src/bridge_tests.rs` failed once on 2026-11-26, on the Linux machine (4 cores), with "the cut ends the loop long before its call limit: 8.04985979s". The test expects the disable to cut a looping direct `search` within 5 s, once the idle wait is over. It ran to its 8 s call limit instead.

## Problem

Seen once, in a full `cargo test --workspace --no-fail-fast` with the build directory on a tmpfs and without kache, when all 1156 tests of the gadget-runtime lib binary ran in parallel. It passed in three other full runs that night. Run alone, `just test-repeat 30 torchsnap-gadget-runtime bridge::tests::a_disable_cuts_a_looping_direct_search_once_the_idle_wait_is_over` passed 30 of 30 (233 s). So it shows only under the load of the whole binary. The cause is not established: either the disable's idle wait starts late under load, or the test's 5 s bound leaves too little room on a busy machine. The log is in the Linux logbook `~/playground/2026_11_25_torchsnap-rewrite-linux`, `logs/*-ram-b-gates-test.log`.

## Impact

A busy machine can make the whole test run red. If the cause is in the bridge and not in the test, a disable on a loaded machine waits for the call limit instead of the idle wait.

## Suggested fix

First reproduce it under load: run the lib binary in a loop with parallel load, for example `just test-repeat` while a build runs. Then check whether the idle wait or the cut is what arrives late. Fix the bridge if the cut comes late, or widen the bound if the test asks for more than the idle wait promises.

## Relations

- Relates to: [Keep a quick command complete when the machine is busy](01M85WDB7PMCZ9MFJ85XG1SVX0-keep-a-quick-command-complete-when-the-machine-is-busy.md), another timing test that fails only under load
