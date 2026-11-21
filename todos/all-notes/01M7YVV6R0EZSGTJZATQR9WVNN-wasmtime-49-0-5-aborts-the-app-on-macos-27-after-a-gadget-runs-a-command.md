---
title: "wasmtime 49.0.5 aborts the app on macOS 27 after a gadget runs a command"
kind: bug
component: gadget-host
impact: high
origin: upstream
tags: [macos]
---
# wasmtime 49.0.5 aborts the app on macOS 27 after a gadget runs a command

The released app uses wasmtime 49.0.5. On macOS 27, a SIGCHLD from a finished child process can interrupt wasmtime's Mach-port trap handler, which then calls `abort`, so Torchsnap can crash once a gadget has run a command. This is wasmtime issue #14393, fixed in wasmtime 50.0.0 (PR #14414) and not backported to 49.x. 49.0.5 also lacks the security fixes of 49.0.6.

## Problem

Gadget commands run through `tokio::process` in `src-tauri/src/caps/command.rs`. The child's SIGCHLD reaches wasmtime's `machports::handler_thread`, which aborts.

Evidence: six crash reports of 2026-11-20 in `~/Library/Logs/DiagnosticReports`, all in `machports::handler_thread`, from the GPUI rewrite's test runs (same wasmtime version and same command path at the time). Not reproduced on the released app itself.

## Decision

Jakob, 2026-11-21: no patch release for `main`. The GPUI rewrite moves to the newest wasmtime, and the next release from the rewrite ends this bug. Close this todo with that release.

## Suggested fix

None on `main`. Check at the rewrite's release that its wasmtime is 50.0.0 or newer.
