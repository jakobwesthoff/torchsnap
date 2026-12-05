---
title: "The control takeover connects to a predecessor while it holds the reactor lock"
kind: bug
component: backend
impact: low
origin: review
tags: [gpui-rewrite, concurrency, linux]
---
# The control takeover connects to a predecessor while it holds the reactor lock

Found in the opus diff review of the control stop work (rw-ctlstop, 2026-11-18). `answers()` in `crates/torchsnap-core/src/control/mod.rs` (around line 100) makes a blocking `UnixStream::connect` to decide whether a predecessor still serves the control socket, and the reactor holds its state lock while it does. Read in the code, not reproduced.

## Problem

On Linux a connect to a socket whose accept backlog is full can block. A `stop` at quit takes the same state lock on the main thread, so it would wait as long as the connect does. macOS refuses such a connect at once, so the shipped build is not affected today.

## Suggested fix

Connect with a nonblocking socket and a short timeout, or decide on the takeover before taking the state lock.
