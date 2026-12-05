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
- `BACKGROUND_ALLOWLIST` in `tests/architecture.rs` has no opener entries.
  The remaining entries are the awaits of model futures and the emblem
  rasteriser.

## Consequences

- A job that already started runs to its end after its window is gone, and
  its result is discarded.
