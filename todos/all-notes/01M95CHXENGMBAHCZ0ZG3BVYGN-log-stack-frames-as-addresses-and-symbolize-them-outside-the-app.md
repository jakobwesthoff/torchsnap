---
title: "Log stack frames as addresses and symbolize them outside the app"
kind: improvement
component: backend
status: needs-discussion
origin: review
tags: [memory, logging]
---
# Log stack frames as addresses and symbolize them outside the app

At the first warning or error, the log file writer resolves the record's stack in the process (`file_log::writer_loop` -> `torchsnap_base::console::Stack::text`), which loads the app's symbol table through gimli: one 6 MB allocation, about 3.7 MB resident, kept for the life of the process. Any run that logs one warning carries it.

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion and decision first (2026-12-06).

## Measurement

Measured on 2026-12-05 on an Apple M4 Pro with macOS 27.0.1, release build of `84e764b6`, as `phys_footprint`.

The first WARN or ERROR record makes the log file writer resolve a stack. gimli then keeps one block of 6160 KB, which `heap` shows until the process ends. It costs the same with every gadget off. The step came with `7f924b831` ("Write the stack of warnings of Torchsnap's own code to the log file"): warm idle +5 MB, launcher open +16 MB. A prototype that passed `Box::new(|_| String::new())` instead of `Stack::text` to the writer in `crates/torchsnap-app/src/logging/file_log.rs`, on top of other prototype changes, brought the warm idle median from 37.7 to 32.8 MB.

## Downsides

- The log file would no longer hold readable stacks; a user's log is only useful after symbolizing it with the matching build, which needs the debug info (dSYM or symbol map) of every release kept and a tool to apply it.
- The console's stack view and the crash report would need the same treatment or a resolver loaded on demand (which brings the table back while the console is open).
- More moving parts in the release (keep symbols per version) for a 5 MB saving.

## If it is done

Write raw frame addresses with the image slide and UUID, add the offline symbolizer, change the console and the tests that read stack text.
