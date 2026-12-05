---
title: "Command output overflow reports a timeout, and output read errors report success"
kind: bug
component: gadget-host
tags: [capabilities]
---
# Command output overflow reports a timeout, and output read errors report success

The output path of `run_child_with_caps` and `read_capped` sends the wrong signal in two ways. Overflow does not stop the child, so it surfaces as a timeout. Read errors surface as a successful run with empty output. (A third finding, partial output collected on timeout and thrown away, is gone: since `92273751` the reader tasks are aborted on timeout, not awaited.)

## Problem
Read in the code, not reproduced. Checked at `6206bf4c` on 2026-11-24 and again at HEAD on 2026-12-05
(line hints below are from the second check).
The run is an awaited request (`CommandCap::start`, at
`crates/torchsnap-caps/src/command.rs`, around line 371) and the output path is
as below.

Two related defects in the output path of
`run_child_with_caps` / `read_capped`:

1. **Overflow doesn't terminate the child, and `Timeout` masks
   `OutputTooLarge`.** `read_capped` (`command.rs`, around lines 1533-1555) sets
   `overflowed` and returns `Ok` without killing the child. The wait
   loop in `run_child_with_caps` (`run_child_with_caps`, around line 1220) does not
   check the flag, so a child producing far more output than the cap
   fills the now-undrained pipe, blocks, never exits, and the timeout
   elapses. `finished_call` (`command.rs`, around lines 1439-1456) reports
   `OutputTooLarge` only after the wait, so the caller receives
   `CommandCapError::Timeout` after the full timeout, when the true
   condition was "output too large". `OutputTooLarge` is only
   reachable when the child's total output fits between `cap + 1` and
   roughly the pipe buffer size above the cap.
2. **Reader errors collapse into "success with empty output".**
   `take_capture` (`command.rs`, around line 1522) returns an empty `Captured`
   when the reader ended with an error. A failed stdout read therefore
   yields `Ok(CommandResult { exit_code: Some(0), stdout: [], .. })`:
   the gadget observes a successful command with empty output and no
   hint of trouble.

The vestigial third tuple element of `read_capped` was removed: the
output now goes into a shared `Captured` buffer (`Captured`, around line 1509).

## Impact
Gadgets get wrong signals. Over-producing commands surface as
timeouts (after the full timeout latency, e.g. 10 s default),
and I/O read failures surface as silently-empty successful runs.
Both misdirect gadget-author debugging.

## Suggested fix
Kill the process group as soon as either reader hits the cap.
Readers can signal via a shared flag or channel selected
alongside `child.wait()`, and the call returns `OutputTooLarge`
distinctly. Propagate reader errors as an error variant instead
of an empty success.
Tests next to the existing stdin tests in `command.rs`
(`a_child_that_never_reads_stdin_is_stopped_at_the_timeout` and its
neighbours): a child that writes far more than `max-output-bytes` and
never exits returns `OutputTooLarge` long before the timeout; a reader
error is an error, not exit code 0 with empty output.
