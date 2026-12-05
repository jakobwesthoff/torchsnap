---
title: "Command output overflow reports a timeout, and output read errors report success"
kind: bug
component: gadget-host
tags: [capabilities]
---
# Command output overflow reports a timeout, and output read errors report success

The output path of `run_child_with_caps` and `read_capped` sends the wrong signal in two ways. Overflow does not stop the child, so it surfaces as a timeout. Read errors surface as a successful run with empty output. (A third finding, partial output collected on timeout and thrown away, is gone: since `8aa2b75e` the reader tasks are aborted on timeout, not awaited.)

## Problem
Read in the code, not reproduced. Rechecked on R3's branch
`rw-r3async` (2026-11-20), where the run became an awaited request
(`CommandCap::start`) and the output path is as below.

Two related defects in the output path of
`run_child_with_caps` / `read_capped`:

1. **Overflow doesn't terminate the child, and `Timeout` masks
   `OutputTooLarge`.** `read_capped` reads at most `cap + 1`
   bytes and then simply returns
   (`read_capped` in `crates/torchsnap-core/src/caps/command.rs`). Nothing kills the
   child when the cap is hit. A child producing far more output
   than the cap fills the now-undrained pipe, blocks, never
   exits, and the one timeout around stdin, wait and drain elapses
   (`run_child_with_caps` in `command.rs`). The caller therefore receives
   `CommandCapError::Timeout` after waiting out the full
   timeout, when the true condition was "output too large". The
   `OutputTooLarge` variant is only reachable when the child's
   total output fits between `cap + 1` and roughly the pipe
   buffer size above the cap.
2. **Reader errors and panics collapse into "success with empty
   output".** In the normal-exit branch (`finished_call` in
   `command.rs`), both the `JoinError` and the
   `io::Result` layers are flattened with `unwrap_or_else`,
   producing `(Vec::new(), false, <error string>)`. The error string is
   immediately discarded by the destructuring
   (`let (stdout_bytes, stdout_over, _) = ...`). A failed stdout
   read therefore yields `Ok(CommandResult { exit_code: Some(0),
   stdout: [], .. })`: the gadget observes a successful command
   with empty output and no hint of trouble.

Relatedly, `read_capped`'s third tuple element is always
`String::new()` (`read_capped` in `command.rs`) and exists only to be
discarded. It is vestigial plumbing from an abandoned error-reporting
design.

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
of an empty success, and remove the vestigial third tuple element.
Tests next to the existing stdin tests in `command.rs`
(`a_child_that_never_reads_stdin_is_stopped_at_the_timeout` and its
neighbours): a child that writes far more than `max-output-bytes` and
never exits returns `OutputTooLarge` long before the timeout; a reader
error is an error, not exit code 0 with empty output.
