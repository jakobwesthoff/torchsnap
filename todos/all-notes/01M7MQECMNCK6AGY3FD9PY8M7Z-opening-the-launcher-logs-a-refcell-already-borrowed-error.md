---
title: "Opening the launcher logs a RefCell already borrowed error"
kind: bug
component: ui
impact: high
origin: request
tags: [gpui-rewrite]
---
# Opening the launcher logs a RefCell already borrowed error

Jakob reported it on 2026-11-17 in his checks of the release bundle built from gpui-rewrite (asqr 01M7MNTJ8E9CCWDS36KMPTW609, answered 13:22). Every time the launcher opens, the developer console shows an error record: `2026-11-17 13:15:30.475 ERROR Torchsnap gpui::window RefCell already borrowed`.

## What the message means

GPUI at the pin wraps the app in `AppCell` (`~/.cargo/git/checkouts/zed-a70e2ad075855582/faf8f0b/crates/gpui/src/app.rs`, around lines 82 to 103): a second borrow of the `App` while one is held panics with "RefCell already borrowed: attempted {kind} App borrow at {location}; existing {kind} borrow group began at {origin}". So some code re-enters the app while it is borrowed, typically a platform callback that AppKit invokes synchronously during a GPUI call (GPUI defers its own appearance callback for this reason, `window.rs` around 1990), or our code calling `update` on a window or entity from inside its own update. The record arrives with target `gpui::window`; the full message with the two locations may be in it but cut in the console row, or the panic is caught somewhere that logs only the first part.

## Suggested approach

1. Find the full text: the record's message and fields as stored, `crash.log`, or stderr of a debug run. The two locations name the culprit.
2. Read the launcher's show path (`crates/torchsnap-app/src/windows/launcher/`, the panel preparation and `makeKeyAndOrderFront`, the fade, the mascot draw at show) for a synchronous AppKit callback into GPUI, and defer it.
3. A test on the test platform can only catch the second kind (our own re-entry); a platform-side one needs the bundle, when Jakob is away from the machine.

The todo for making stack traces of such records reachable (filed together with this one) is what Jakob asked for in the same note.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
