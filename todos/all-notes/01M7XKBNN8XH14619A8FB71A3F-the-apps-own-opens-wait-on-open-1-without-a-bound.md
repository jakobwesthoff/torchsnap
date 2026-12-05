---
title: "The app's own opens wait on open(1) without a bound"
kind: bug
component: backend
status: blocked
origin: implementation
tags: [gpui-rewrite, concurrency]
---
# The app's own opens wait on open(1) without a bound

Found while planning the bound on the opener imports' wait on open(1) (2026-11-20). That work bounds the opens a gadget makes. The opens of the app's own windows go through `OpenerJobs` (`crates/torchsnap-app/src/models/opener_jobs.rs`, ADR 0106) and stay unbounded, so an open(1) that does not return holds a thread of core's blocking pool for as long as it runs. Every further click on such a link or path holds another one.

## Problem

`OpenerJobs::run` hands each `open_url`, `open_path`, `reveal_path` and `reveal_nearest` call to the blocking pool, and the platform opener waits for `/usr/bin/open` to exit. Read in the code, not reproduced (2026-11-20). The fast failures measured that day (a missing path, a bad app name) return in under 10 ms. Cases that can hold open(1) cannot be tried without mounting or launching something:

- a path on an unresponsive network volume: `mount_nfs(8)` says only an `intr` mount fails a delayed call on a signal and only a `soft` mount fails it after its retries, so on a hard mount the path check can wait for the server without a bound;
- LaunchServices' handling of the open (a first-launch prompt, an app that hangs while it launches): nothing says whether open(1) waits for it.

## Impact

A stuck open costs a pool thread, not the UI: the window gets no answer and logs nothing until open(1) returns. ADR 0106 says a job that started runs to its end after its window is gone.

## Suggested fix

The gadget-side work adds `OpenLimit { deadline, cancel }` as a last parameter of `torchsnap_platform::Opener::{open_url, open_path, reveal_path}` and a bounded wait in the macOS opener (`crates/torchsnap-platform/src/macos/opener.rs`, `open_with`): poll `try_wait` every 10 ms, at the deadline kill open(1)'s process group, hand an unreaped child to a reaper thread, and return "open did not finish in time and was stopped". `OpenerJobs::run` passes `OpenLimit::none()` there and keeps today's behaviour. This todo gives it a fixed deadline instead. The failure then reaches the existing warning ("cannot open <link>: ..."); no window shows a message (ADR 0106).

Test: with a recording opener, `OpenerJobs` passes a limit with a deadline for each of its four calls. The kill and reap path itself is covered by the platform tests of the bounded wait.

## Open questions

- The deadline: long enough for a slow LaunchServices start, short enough that clicks cannot pile up threads. No number is measured.
- Whether ADR 0106 gets a line for the bound.

## Relations

- Depends on: [An opener import waits on open(1) without a timeout or a cut](01M7XF931Q1D7AVMEEB0N9DKEP-an-opener-import-waits-on-open-1-without-a-timeout-or-a-cut.md)
