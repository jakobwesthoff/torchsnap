---
title: "Keep a quick command complete when the machine is busy"
kind: bug
component: gadget-host
origin: implementation
tags: [concurrency, testing, capabilities, gpui-rewrite]
---
# Keep a quick command complete when the machine is busy

`caps::command::tests::a_command_that_lets_go_of_its_pipes_has_complete_output`
(`crates/torchsnap-core/src/caps/command.rs`, added in c933a9f2) failed
once on 2026-11-24 with `assertion failed: !result.output_incomplete`
while other builds loaded the machine, and passed 10 of 10 runs alone
right after (log in the GPUI rewrite logbook,
`plans/lead-u7-check-6b899cb8.log`). The test runs
`/bin/sh -c "echo done"` through `run_raw` and expects complete output.

## Problem

`output_incomplete` is set when the drain grace after the child's exit
ends while the pipes are still held. Hypothesis, not verified: on a
loaded machine the grace can end before the runtime reads the pipes' end
of file, so a command whose children did not hold the pipes is reported
as incomplete. If that holds, it is a product bug (a gadget sees
`output-incomplete` for a normal command), not only a flaky test.

## Suggested approach

Reproduce under load first (several parallel test runs or a CPU hog),
then decide: count the grace from the moment the runtime polls the pipes
again rather than from the exit, or check for end of file before marking
the output incomplete. The test itself should then hold on a loaded
machine without a longer sleep, like the fifo-gated tests in the same
module ("waiting for the child, not for the clock").
