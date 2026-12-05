---
title: "Hand links and paths to NSWorkspace instead of waiting on open(1) with a deadline, a cancel flag and a process-group kill"
kind: refactor
component: platform
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, macos]
---
# Hand links and paths to NSWorkspace instead of waiting on open(1) with a deadline, a cancel flag and a process-group kill

Found in the simplification review of 2026-11-29. Every open of a URL or a path, and every reveal in Finder, runs `/usr/bin/open` as a child process and waits for it to exit. Because nothing bounds how long `open(1)` takes, each call carries an `OpenLimit` (a deadline and a cancel flag), the platform polls the child every 10 ms, puts it in a process group of its own and kills the group at the limit, and every caller picks a limit: 30 s for windows and built-in gadgets, the guest call's ceiling for a WASM gadget. AppKit's `NSWorkspace` hands the same request to LaunchServices without a child process and answers on a completion handler, so no thread waits and nothing needs killing.

## Finding

- `crates/torchsnap-platform/src/macos/opener.rs` (235 lines, tests 558): `open_with`, `wait_within` (poll every `POLL_INTERVAL` = 10 ms), `stop_open` (`killpg(SIGKILL)` with a `SAFETY` block), `reap_in_background`, `Stop::{Cancelled, OutOfTime}`, the `--` end-of-options guard.
- `OpenLimit` twice: `crates/torchsnap-platform/src/lib.rs:134` and `crates/torchsnap-host-api/src/host.rs:105`, with `OPEN_TIMEOUT` (30 s) at `host.rs:114`; passed through `HostServices::open_*`, `torchsnap-caps/src/opener.rs` (`OpenerBackendFn`), the fakes (`platform/src/fake/opener.rs`, `host-api/src/host_testing.rs`), the headless example, `builtin-gadgets/src/app_launcher.rs:509-514`, `system_preferences.rs:278`.
- The guest side: `crates/torchsnap-gadget-runtime/src/runtime/host/opener.rs` builds the limit from the call's ceiling and the abort flag, holds a `host_wait` guard so the wait is not charged as compute, and turns a cut or a ceiling into a trap (`opened`).
- The app side: `crates/torchsnap-app/src/models/opener_jobs.rs` (135 lines, tests 371) runs every opener call of a window on the blocking pool so the wait holds no GPUI thread (ADR 0092, run gadget, untrusted-input and opener calls of windows on core's blocking pools).

## Why it is worth less than it costs

The case it serves: `open(1)` that does not return, for a path on a hard-mounted network volume that does not answer, or a launch that hangs. That is rare, and the subprocess is what makes it costly: a blocked child must be bounded and killed, so the bound has to reach every caller, including the guest call's budget. `NSWorkspace.open(_:configuration:completionHandler:)` and `activateFileViewerSelecting(_:)` do not block the caller; LaunchServices does the slow part in its own process. What stays is how long the caller waits for the completion handler before it reports success or failure, which is a plain timeout on a channel, with nothing to kill.

## Proposal

Implement the macOS `Opener` with `NSWorkspace`: `openURL:configuration:completionHandler:` for URLs and paths (as file URLs), `activateFileViewerSelectingURLs:` for reveal. Wait for the completion handler up to a fixed host constant (a few seconds) and report "the system did not answer" after it; a late answer is dropped. Remove `OpenLimit` (both copies) and the limit parameter from `Opener`, `HostServices` and the caps, the process-group kill and the polling, and the guest-side ceiling and `host_wait` for opener calls (which also simplifies the wall-time todo below). Decide separately whether `OpenerJobs` still needs the blocking pool (a wait of a few seconds on a channel can be an async await instead).

What is lost: the guarantee that a hung open ends a process (no process exists), and the exact error text "open exited with <status>"; a failure comes back as the `NSError` of the completion handler. `open(1)`'s `--` guard is not needed, since no arguments are parsed.

Platform: the Linux and Windows backends (`unsupported/opener.rs`, and the Linux port todo) keep a process-based opener of their own; this changes the macOS backend and the shared signature.

## Effort and risk

Medium. `objc2-app-kit` with the `NSWorkspace` feature is already a dependency of the platform crate (`crates/torchsnap-platform/Cargo.toml:36`; `macos/icons.rs` and `application_lookup.rs` use `NSWorkspace`), so no new crate; the open question is the main thread: `NSWorkspace` open calls are documented as thread-safe, but check on the supported macOS versions (`packaging/macos/min-macos`). Check the opener tests (they drive a fake `open` program today), the WASM opener tests in `crates/torchsnap-gadget-runtime/src/runtime/host/opener_tests.rs`, ADR 0092 and ADR 0098 (bound what a gadget guest may use, "Time in the host"), which both describe the open(1) wait.

## To assess

- Does `NSWorkspace` ever block the calling thread for a path on an unresponsive network volume (the case that motivated the bound)? Try it once with an unmounted SMB share before deciding.
- Should a gadget's open report success when LaunchServices accepted the request, without waiting for the completion handler at all?

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: medium. Mac-only.
- Holds against the code (opener.rs 235 lines, `OpenLimit` twice, 10 ms poll, process-group kill, the guest `host_wait` guards). `objc2-app-kit` with `NSWorkspace` is already a dependency.
- What needs work first: the todo's own check (an unresponsive SMB share) must run on the Mac before any code changes, and the Linux port keeps a process opener, so the shared signature must still allow a bound there. Then decide whether `OpenerJobs` keeps the blocking pool.
- Depends on: Mac access (todo 01M8EG6PGT). Order after 01M8MJV7J6.

## Relations

- Relates to: [Count a gadget call's time limit in wall time and drop the compute budget with its ceiling](01M8MJV7J6W83S0DZXMD0015J2-count-a-gadget-calls-time-limit-in-wall-time-and-drop-the-compute.md), the opener is one of the two waits that the compute budget credits

Found by Opus in the review of 2026-11-29 (simplification).
