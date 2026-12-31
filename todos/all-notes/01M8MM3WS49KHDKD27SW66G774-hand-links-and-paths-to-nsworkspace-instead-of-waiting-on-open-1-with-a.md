---
title: "Hand links and paths to NSWorkspace instead of waiting on open(1) with a deadline, a cancel flag and a process-group kill"
kind: refactor
component: platform
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, macos]
---
# Hand links and paths to NSWorkspace instead of waiting on open(1) with a deadline, a cancel flag and a process-group kill

Found in the simplification review of 2026-11-29. Every open of a URL or a path, and every reveal in Finder, runs `/usr/bin/open` as a child process and waits for it to exit. Because nothing bounds how long `open(1)` takes, each call carries an `OpenLimit` (a deadline and a cancel flag), the platform polls the child every 10 ms, puts it in a process group of its own and kills the group at the limit, and every caller picks a limit: 30 s for windows, the time left of the call's wall-time limit (60 s quick, 120 s long) for a WASM gadget. AppKit's `NSWorkspace` hands the same request to LaunchServices without a child process and answers on a completion handler, so no thread waits and nothing needs killing.

## Finding

- `crates/torchsnap-platform/src/unix/open_runner.rs` (277 lines, tests 649 on 2026-12-26) starts the program, polls it every 10 ms, kills its process group at the limit and reaps it. macOS and Linux share it: `macos/opener.rs` (70 lines) runs `open(1)` through it, `linux/opener.rs` the desktop's opener.
- `OpenLimit` twice: `crates/torchsnap-platform/src/lib.rs` and `crates/torchsnap-gadget-services/src/host_api/host.rs`, with `OPEN_TIMEOUT` (30 s) at `host.rs`; passed through `SystemServices::open_*`, `crates/torchsnap-gadget-services/src/caps/opener.rs` (`OpenerBackendFn`), the fakes (`platform/src/fake/opener.rs`, `host_api/host_testing.rs` of `torchsnap-gadget-services`) and the headless example. The link opener of the guest lane has a limit of its own, `LINK_OPEN_TIMEOUT` (10 s, `crates/torchsnap-gadget-runtime/src/guest_lane.rs`).
- The guest side: `opener.rs` and `launchables.rs` in `crates/torchsnap-gadget-runtime/src/runtime/host/` build the limit from the call's deadline (its start plus its limit) and the abort flag, and turn a cut or a passed deadline into a trap (`opened`). The wait counts as wall time like any other time in the call.
- The app side: `crates/torchsnap-app/src/models/opener_jobs.rs` (135 lines, tests 371) runs every opener call of a window on the blocking pool so the wait holds no GPUI thread (ADR 0039, run gadget, untrusted-input and opener calls of windows on core's blocking pools).

## Why it is worth less than it costs

The case it serves: `open(1)` that does not return, for a path on a hard-mounted network volume that does not answer, or a launch that hangs. That is rare, and the subprocess is what makes it costly: a blocked child must be bounded and killed, so the bound has to reach every caller, including the guest call's deadline. `NSWorkspace.open(_:configuration:completionHandler:)` and `activateFileViewerSelecting(_:)` do not block the caller; LaunchServices does the slow part in its own process. What stays is how long the caller waits for the completion handler before it reports success or failure, which is a plain timeout on a channel, with nothing to kill.

## Proposal

Implement the macOS `Opener` with `NSWorkspace`: `openURL:configuration:completionHandler:` for URLs and paths (as file URLs), `activateFileViewerSelectingURLs:` for reveal. Wait for the completion handler up to a fixed host constant (a few seconds) and report "the system did not answer" after it; a late answer is dropped. `open_runner.rs`, its process-group kill and its polling stay for Linux, which starts a program for every open, so `OpenLimit` stays in the shared signature and macOS takes it as the longest wait for the handler. What goes is the `Opener`'s use of the runner. Starting an app (`macos/launch.rs`) and opening a settings pane (`macos/system_settings.rs`) run `open(1)` through it too, so the runner stays on macOS unless they move to `NSWorkspace` as well. Decide separately whether `OpenerJobs` still needs the blocking pool (a wait of a few seconds on a channel can be an async await instead).

What is lost: the guarantee that a hung open ends a process (no process exists), and the exact error text "open exited with <status>"; a failure comes back as the `NSError` of the completion handler. `open(1)`'s `--` guard is not needed, since no arguments are parsed.

This is a smaller gain than when the review found it, since the kill and poll code now serves Linux as well.

## Effort and risk

Medium. `objc2-app-kit` with the `NSWorkspace` feature is already a dependency of the platform crate (`crates/torchsnap-platform/Cargo.toml:34`; `macos/icons.rs` and `application_lookup.rs` use `NSWorkspace`), so no new crate; the open question is the main thread: `NSWorkspace` open calls are documented as thread-safe, but check on the supported macOS versions (`packaging/macos/min-macos`). Check the opener tests (they drive a fake `open` program today), the WASM opener tests in `crates/torchsnap-gadget-runtime/src/runtime/host/opener_tests.rs`, ADR 0039 and ADR 0045 (bound what a gadget guest may use, "Time in the host"), which both describe the open(1) wait.

## To assess

- Is the change still worth it, as the runner and `OpenLimit` stay for Linux?
- Does `NSWorkspace` ever block the calling thread for a path on an unresponsive network volume (the case that motivated the bound)? Try it once with an unmounted SMB share before deciding.
- Should a gadget's open report success when LaunchServices accepted the request, without waiting for the completion handler at all?

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: medium. Mac-only.
- Held against the code of that day, before Linux shared the runner. `objc2-app-kit` with `NSWorkspace` is already a dependency.
- What needs work first: the todo's own check (an unresponsive SMB share) must run on the Mac before any code changes, and Linux keeps a process opener, so the shared signature must still allow a bound there. Then decide whether `OpenerJobs` keeps the blocking pool.
- Depends on: Mac access (todo 01M8EG6PGT). The call's time limit is wall time since ADR 0045, so this work touches no compute clock and no ceiling.

## Relations

- Blocked by: Mac access (todo 01M8EG6PGT)

Found by Opus in the review of 2026-11-29 (simplification).
