---
title: "Report a failed read of a command's output instead of a success without output"
kind: bug
component: gadget-host
tags: [capabilities]
---
# Report a failed read of a command's output instead of a success without output

A gadget can run a command and gets its output. When the host fails to read the command's stdout or stderr, the gadget is told that the command succeeded and wrote nothing.

## Problem

Read in the code on 2027-01-02, not reproduced. `take_capture` in `crates/torchsnap-gadget-services/src/caps/command/child.rs` returns an empty `Captured` when the reader of a pipe ended with an error or its task failed. A failed read of stdout therefore yields `Ok(CommandResult { exit_code: Some(0), stdout: [], .. })`, with no hint of trouble.

## Impact

Rare, as reading a pipe seldom fails. When it does, the gadget works on with an empty output that the command never gave, and the author looks for the fault in the command.

## Suggested fix

Return the reader's error as an error of the call instead of an empty success. Add a test beside the others in `command/child_tests.rs`: a reader error is an error, not exit code 0 with empty output.
