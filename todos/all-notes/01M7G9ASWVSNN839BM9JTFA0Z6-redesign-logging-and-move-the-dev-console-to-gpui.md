---
title: "Redesign logging and move the dev console to GPUI"
kind: feature
component: backend
status: blocked
origin: discussion
tags: [gpui-rewrite, logging]
---
# Redesign logging and move the dev console to GPUI

Jakob is not happy with today's structured, tree-shaped logging and gave the rewrite free rein to redesign how logging and the dev console work (round 2c, "tob dich aus"). His concrete feedback in round 4 (2026-11-15T19:48): the overview shows durations but not what happened (for example that a gadget loaded and what followed); entries seem to be missing; tree nodes must be opened to see anything meaningful and the node itself is not the meaningful object; host-side logging lacks the gadget context; the logging API is not good. So the new design makes every meaningful host and gadget event a readable entry of its own (gadget loaded, what it registered, what failed), puts the gadget context on host entries, makes the top-level entry the meaningful object (no clicking into trees), keeps durations as attributes, and offers a better logging API. Orient on proven designs (tracing spans and events, structured fields) and discuss with several agents. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH (D19, D22), REL, DOCS are the plan files named in the plan todo.

## Fixed points (Jakob and ARCH D22)

- The dev console is opt-in through the setting `devConsole.enabled` (bool, default false, General page, Advanced). While off nothing is collected: no ring buffer, no subscription, the app logger forwards nothing. The tray item and the launcher's "Developer Tools" catalog entry are hidden; a `ShowDevtools` host effect is filtered while off. Turning the setting off frees the buffer and closes the console window.
- Host errors appear in the console (todo `01KWG2FTAE87ZZD75QGCPA6TTZ`: they go only to stderr today). A crash writes `crash.log` (panic hook) and a one-time note is shown in the console when a console window is built (`crash.seen` marker after display); with the console off the note waits and `crash.log` stays on disk, no bypass of the opt-in.
- No selectable text: copy per row and copy all instead (Jakob: probably better).
- Records enter through the `log` macros in app, ui and platform crates and through one function in core that gadgets' WIT log calls reach; `ConsolePort` offers a stream and a clear call; `ConsoleModel` lives with the window; the buffer has a stated bound.

## Scope

- LG1 design (Fable-class judgement across core, the WIT logging import, the app logger and a window), no code: ADR 0084 draft (Proposed until Jakob or the lead accepts) and a design note. It answers Jakob's six requirements above as acceptance items, compares `tracing` with at least one other logger, gets a second design opinion before it becomes Proposed, may change the WIT logging import if justified, uses probe PB5's numbers (what a row can cost in a 10,000-row list), names which React console behaviours are dropped, and states what the console shows (filters, counts, copy per row and all, no selection).
- LG2 core: `crates/torchsnap-core/src/console/` with the record type, the bounded collection that exists only while the setting is on, the gadget log entry point, stream and clear for `ConsolePort`, the forwarding target of the app logger. Copies what survives of `wasm/logging` and the devtools commands; the old `LoggingSystem` keeps compiling for `src-tauri` until removal.
- F11 logger, panic hook, lints: the `log` crate logger in `app/log.rs` (stderr in debug builds, forwarding to LG2 only while the console is on), the `crash.log` panic hook with a subprocess test, `disallowed-macros`, core's `eprintln!` calls moved to `log` (none left in the four crates).
- WC console window: `windows/console/`, `ConsolePort`, adapter, fake, `ConsoleModel`; list on `VirtualList` with follow-tail and an "N new" pill, filters (multi `Select`, `FilterPill`, filter field), copy per row and all, clear (Cmd+K), focus filter (Cmd+F), a dropped-records banner that hides no row. Opens only while the setting is on.
- ADR 0084 accepted and completed. Doc notes: `logging-and-dev-console-opt-in`, `dev-console`. The public docs (`development/devtools.mdx` and its screenshots) change later through a doc todo, wording unchanged now.

## Done when

- The window and core tests cover the four behaviours of the old console todos `01KWG3KFADNZPRPK0BQ0XA8055` to `...8058`: no record lost between history and live (subscribe then history under a concurrent writer), no leaked stream (leak test: the stream closes on window close; todo `01KWG3KFADNZPRPK0BQ0XA8056`), a source filter that does not invert, a dropped banner that hides no row. Those four todos are deleted at removal after this.
- D22's test: setting off, burst of log calls, no record held; the bound holds under load; the crash note subprocess test.
- Packages order: LG1, then LG2 and F11, then WC (needs the component library: scrolling, select, text field, base controls; the shell and the tray).

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Build the four-crate skeleton and test gates for the GPUI app](01M7G96Y6PP01KB41FF0W9BCY2-build-the-four-crate-skeleton-and-test-gates-for-the-gpui-app.md)
- Relates to: [Host errors go only to stderr and are invisible in a packaged app](01KWG2FTAE87ZZD75QGCPA6TTZ-host-errors-go-only-to-stderr-and-are-invisible-in-a-packaged-app.md), solved by the console
- Relates to: [Devtools log subscription is never torn down, leaking a backend stream](01KWG3KFADNZPRPK0BQ0XA8056-devtools-log-subscription-is-never-torn-down-leaking-a-backend-stream.md), becomes the leak test
