# 106. Run every opener call of windows on core's blocking pool

Date: 2026-11-17

## Status

Accepted

Amends [102. Run gadget port calls of windows on core's blocking pool and untrusted image decodes on a pool of their own](0102-run-gadget-and-untrusted-input-port-calls-of-windows-on-core-s-blocking-pool.md)

## Context

ADR 102 limited the blocking pool to port calls that run gadget code or
read bytes a gadget supplied, and let three `Opener` calls stay on GPUI's
background executor: the launcher's "Show file", the update window's links
and the links of settings pages. The opener waits for the system to start
the handler, and GPUI's macOS dispatcher does not catch a panic in a
background task. Two more window calls handed a link or a path to the
opener on the main thread: the emblem link of the General page and its
Acknowledgements button.

The macOS opener waits for `/usr/bin/open` to exit, and nothing documents
how long that takes. A path on a hard-mounted network volume that does not
answer can hold the path check without a bound. A job whose open(1) does
not return holds a thread of core's blocking pool, and every further click
on such a link or path holds another.

## Decision

- Every call of a window to the platform's `Opener` (`open_url`,
  `open_path`, `reveal_path`) runs on core's blocking pool through
  `OpenerJobs` in `models/`, which holds a `BlockingPool`. This covers the
  launcher's "Show file", the update window, the links of settings pages,
  the emblem link and the Acknowledgements button.
- A failure of the opener, a panic in it and a lost job are logged as one
  warning by `OpenerJobs` ("cannot open <link>", "cannot open <path>" or
  "cannot show <path>", then the cause). No window shows a message for
  them.
- Each call waits for the system at most 30 seconds (`OPEN_WAIT` in
  `torchsnap_core::host`), counted from the start of its job on the pool,
  so time in the pool's queue does not count. At that point the platform's
  opener ends open(1) and its process group, and the call fails with the
  warning above, whose cause reads "open did not finish in time and was
  stopped". Nothing cancels a call earlier.
- The built-in gadgets App Launcher (open and reveal an app) and System
  Settings (open a pane) give their opens the same bound, counted from the
  open. Their time-out reaches the launcher's footer as the action's
  failure.
- `BACKGROUND_ALLOWLIST` in `tests/architecture/modules.rs` has no opener entries.
  The remaining entries are the awaits of model futures and the emblem
  rasteriser.

## Consequences

- A job that already started runs to its end after its window is gone, and
  its result is discarded. That end comes at most `OPEN_WAIT` after the
  job started.
- A second open while one waits runs as a job of its own with its own
  bound.
- Ending open(1) ends only the wait: a link or file that LaunchServices
  already has may still open after the warning.
- An open(1) stuck in the kernel, such as in the path check on an
  unresponsive network mount, dies only when that call returns. A thread
  of its own outside the pool reaps it.
- `OpenerJobs::reveal_nearest` looks for the nearest path that exists
  (the Developer page's log file may not exist yet) in the job itself.
  That look has no bound, since there is no process to end.
