---
title: "Let error records carry a stack trace that can be looked at"
kind: improvement
component: backend
origin: request
tags: [gpui-rewrite, logging, error-handling]
---
# Let error records carry a stack trace that can be looked at

Jakob reported it on 2026-11-17 in his checks of the release bundle built from gpui-rewrite (asqr 01M7MNTJ8E9CCWDS36KMPTW609, answered 13:22). Seeing the `RefCell already borrowed` error record on every launcher open, he said the error must be fixed first, "aber um den zu finden bräuchten wir ja erstmal überhaupt nen stacktrace": there is no way today to see where an error record like that came from.

## Goal

For error records (at least those from panics and from the `log` crate at error level), the developer console can show a stack trace, for example as a field that the row expands or copies, so a problem seen in the console can be traced to code without a debugger.

## Considerations

- Capturing `std::backtrace::Backtrace` costs time; capture it only for error level and only while the console is on (or in debug builds), never per info record.
- Release builds may be stripped (todo 01M7MQ1GM25DGX9J9AJ1CRCD16 decides that), which leaves only addresses; the docs say how to symbolise them.
- Panics caught by GPUI or by our hooks: the panic hook already writes a backtrace to `crash.log` (`crash.rs`); the review todo 01M7MPRS6DA7D2819431SX2HSF says recovered panics are reported as crashes. A recovered panic should become a console error record with its backtrace field instead.
- The trap backtrace of a gadget already travels as the record field `trap` (decided 2026-11-17); the same field style fits.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
