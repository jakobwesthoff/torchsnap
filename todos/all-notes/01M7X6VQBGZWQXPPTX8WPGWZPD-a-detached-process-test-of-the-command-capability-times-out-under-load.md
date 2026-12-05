---
title: "A detached-process test of the command capability times out under load"
kind: bug
component: gadget-host
impact: low
horizon: next
origin: implementation
tags: [gpui-rewrite, testing]
---
# A detached-process test of the command capability times out under load

`caps::command::tests::a_detached_process_does_not_outlive_a_normal_exit` in `crates/torchsnap-core/src/caps/command.rs` failed once with a Timeout on 2026-11-20 while R3's branch merged its fix batch under parallel builds. Ten reruns were green. The first failure is kept in the GPUI rewrite logbook as `plans/rw-r3async-check-mergert-flaky-command-1.log`, the reruns as `plans/rw-r3async-flake-detached-10runs.log`.

## Problem

Observed once under load, not reproduced on a quiet machine (2026-11-20). The test is older than R3.

## Suggested fix

Find what the test waits for with a fixed timeout and replace that wait with a signal the child process or the cap gives (a pipe closing, a pid gone), so load can stretch it but not break it. Run it 10 times under parallel builds to confirm.

## Decisions

- 2026-11-20, Jakob: file it and implement it in the running GPUI rewrite round.
