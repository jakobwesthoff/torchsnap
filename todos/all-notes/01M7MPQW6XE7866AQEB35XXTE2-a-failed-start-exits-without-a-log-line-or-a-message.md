---
title: "A failed start exits without a log line or a message"
kind: bug
component: backend
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, error-handling, logging]
---
# A failed start exits without a log line or a message

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O1-2, at `542da996`). When core fails to start, Torchsnap exits with code 1 without flushing the log file and without telling the user anything. A packaged app just vanishes, usually without a trace.

## Problem

`crates/torchsnap-app/src/start.rs` (around lines 147-150) logs `the core did not start: {error:#}` and returns false; `main.rs` (around lines 40-41) calls `std::process::exit(1)`. In a release build `FileSink::write` only queues the line for the writer thread (`file_log.rs`, around 179-185); only `Logger::flush` waits (`log.rs`, around 185-193), and it is called only in `app_state::shutdown`, which this path never reaches. `process::exit` does not join the writer, so the one line that explains the failure races the exit. The app runs as Accessory (no Dock icon) and shows no alert. Read in the code (2026-11-17).

Triggers in `adapters/core.rs` (around 194-372): an unparsable settings.json, a frecency database that fails to open, a website-metadata cache directory that cannot be created, app directories that cannot be resolved.

## Impact

The app never starts from the login item, Dock or Spotlight, with nothing in `~/Library/Logs/Torchsnap/torchsnap.log` (the trace ADR 0091 exists for) and nothing on screen.

## Suggested fix

Flush the logger on the failed-start path before exiting. Show a blocking alert through the platform crate: "Torchsnap could not start: <first line>. Details in ~/Library/Logs/Torchsnap/torchsnap.log".

## Test

`start::run` with a failing core and a counting fake logger asserts that flush ran. Integration: an isolated profile whose core cannot start exits 1 and leaves the log line.

## Relations

- Relates to: [An unparsable settings.json stops Torchsnap at every launch](01M7MPQW4D6DKWNYAZ0GRCBFB3-an-unparsable-settings-json-stops-torchsnap-at-every-launch.md), the most likely trigger
