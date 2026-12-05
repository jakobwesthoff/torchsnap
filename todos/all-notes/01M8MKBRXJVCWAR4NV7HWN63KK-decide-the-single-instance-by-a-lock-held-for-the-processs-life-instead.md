---
title: "Decide the single instance by a lock held for the process's life instead of probing a socket"
kind: refactor
component: platform
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, macos, concurrency]
---
# Decide the single instance by a lock held for the process's life instead of probing a socket

One Torchsnap per user is decided by a Unix socket: whoever binds it is the primary, and a later process pings the socket to find out whether its owner is alive, dead or silent, retries, and takes a silent one over after five seconds. A file lock that the primary holds until it exits answers the same question without any probing, because the kernel releases the lock when the process dies. The socket would remain only as the way to hand a launch to the primary.

## Finding

`crates/torchsnap-platform/src/macos/single_instance.rs` (811 lines; `single_instance_tests.rs` 990 lines; `crates/torchsnap-app/tests/single_instance_processes.rs` runs real processes against it):

- `acquire_role` (lines 674-710): take a lock file for the duration of the start only (`lock_endpoint`, "without it, two processes that both find the endpoint stale could remove each other's fresh socket"), try to bind, on `AddrInUse` call `probe`, and loop: `Alive` means secondary, `Dead` removes the stale socket and binds again, `Silent` waits and after `retry_window` (5 s) takes the endpoint over with a warning.
- `probe` (lines 596-622): a ping with a one-second wait; a refused connection counts as dead "only when three tries in a row see it", since "a listener whose backlog is full refuses like a dead socket on macOS".
- `Timing` (lines 485-505) holds the three durations, `Probe` the three answers, `bound_file`/`file_id` remember which socket file is ours so that release removes only that one, `remove_stale_endpoint` removes a leftover.
- The lock file already exists; it is released as soon as the role is decided.

## Why it is worth less than it costs

Everything in the probe exists because a socket file cannot say whether its owner lives: a leftover file, a full backlog and a hung primary all look alike from outside. That is why there are three answers, three retries and a takeover rule, and why the tests need real processes and timings. A lock held for the life of the process has none of these states. It is either held (a primary runs) or free (none does), and a crash frees it.

The case the takeover serves, a primary that holds the endpoint but does not answer for five seconds, would with a lifetime lock mean "Torchsnap is running and stuck". Starting a second instance next to a stuck one, which is what the takeover does, shares the profile, the settings file and the databases with it. An error is the better answer there.

## Proposal

The primary takes an exclusive lock on the lock file and keeps the file open until it exits. A process that gets the lock removes any leftover socket (it is certainly stale), binds and serves. A process that does not get the lock is a secondary: it connects and forwards its launch, retrying a refused connection for the short time a primary may need between taking the lock and binding, and exits with a message when that fails. Delete `probe`, `Probe`, the ping request, the three-refusal rule, the silent takeover, `file_id` and `bound_file`; `Timing` shrinks to the forward retry.

A step further, to weigh: macOS itself starts an app bundle only once per user (LaunchServices activates the running copy and delivers opened files through the open-URLs callback, which `crates/torchsnap-app/src/bridge/open_intake.rs` already takes). The guard then serves only a second start of the bare binary, from a terminal or a test. If such a start may simply exit with "Torchsnap is already running", the forwarding socket, its protocol and the launch buffer go as well, and `torchsnap <archive>` in a terminal is replaced by `open <archive>`.

What would be lost: with the lock alone, a hung primary is no longer replaced by a new start. With the further step, a command-line launch no longer shows the launcher of the running instance or hands it an archive.

## Effort and risk

Medium. The platform module and its tests, the process test of the app, the `SingleInstance` trait (`acquire`, `forward`, `release` stay), the fake. The socket location code (`endpoint_location`, `short_dir`, the temp directory checks) stays for as long as there is a socket; the control socket uses the same functions. An update restart must be checked: the new process starts while the old one exits, so it has to wait for the lock for a moment instead of failing.

## To assess

- The restart after an update and after `restart_to_apply`: how does the relaunch order look, and how long must the new process wait for the lock?
- Is a hung primary a case that was seen? The takeover reads like a defence against one.
- Does the test harness (test instances on throw-away profiles) rely on the takeover?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do for the lifetime lock. The further step (drop the forwarding socket, rely on LaunchServices) is a separate product call and not part of this.
- Holds. `prepare_socket_dir` is shared with the control socket, whose private-directory bind is gone (ADR 0057); `CONTROL_PRIVATE_DIR_RESERVE` in `macos/single_instance.rs` still reserves room for that directory and can go with this change.
- Mac-only code (`macos/single_instance.rs`) and a real-process test: needs a Mac run. Check the update relaunch order (the new process must wait for the lock briefly).
