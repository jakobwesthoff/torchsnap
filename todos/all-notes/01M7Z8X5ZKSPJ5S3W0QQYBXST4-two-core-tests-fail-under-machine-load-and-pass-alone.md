---
title: "Two core tests fail under machine load and pass alone"
kind: bug
component: gadget-host
origin: implementation
tags: [testing]
---
# Two core tests fail under machine load and pass alone

Two tests in `crates/torchsnap-core` failed in the lead's gate runs of 2026-11-21 while three builds ran at once. Each passed 20 of 20 runs alone. Neither test is fixed yet.

## Problem

Both are reproduced only under load; the causes below are read in the code, not confirmed by a run.

1. `wasm::runtime::lane::tests::a_second_close_of_the_lane_keeps_the_close_an_open_still_running_is_owed` (`crates/torchsnap-core/src/wasm/runtime/lane.rs`, around line 2495). The last assertion fails with left `[]`, right `["ended 1 Disabled"]` ("one end"). The test closes the lane twice while an open is held, releases the open, calls `wait_idle`, then reads `received.so_far()`. `view_sink` forwards the view's messages through a helper thread into a std channel, and `so_far` drains that channel with `try_recv` without waiting. `wait_idle` waits for the lane to drain, not for that thread, so on a loaded machine the `Ended` message can still be in transit when `so_far` runs. The timing it depends on is the scheduling of the forwarding thread.

2. `caps::command::tests::a_detached_process_does_not_outlive_a_normal_exit` (`crates/torchsnap-core/src/caps/command.rs`, around line 3881). `run_raw(...)` returns `Err(Timeout)`, so `.expect("the shell exits normally")` panics. The listener thread then panics too, with a `SendError` at `heard_tx.send(Heard::End).expect("the test listens")` (around line 3715), because the test already dropped its receiver; that second panic is a follow-up, not a second bug. `Timeout` comes from two places in `run_child_with_caps`: the call ceiling (10 000 ms in this test) and `PIPE_DRAIN_GRACE` (500 ms), the time the stdout and stderr readers get to reach end of file after the shell exited. The shell first opens the fifo for writing, which blocks until the listener thread has opened it for reading, then forks the background `sleep` and exits. The test already applies the redirections before the fork, so the background process does not hold the call's pipes. What stays timing-dependent is the real-time 500 ms grace for the readers after the exit, plus the thread and process scheduling before it. Which of the two sources fired is not visible in the failure message.

## Impact

A red gate run on a busy machine that does not point at a real regression, which costs a rerun and makes later real failures easier to dismiss.

## Suggested fix

Test first: make each test fail on demand under the cause named above (for the lane test, delay the forwarding thread; for the command test, delay the readers past the grace), then fix.

- Lane test: wait for the message with `received.wait(1)` (as `open_session` does) before asserting, then assert that exactly one end arrived.
- Command test: make the failing source visible first (distinguish the ceiling from the drain grace in the message), then decide whether the test needs a wider grace or a different way to know the shell has exited.
