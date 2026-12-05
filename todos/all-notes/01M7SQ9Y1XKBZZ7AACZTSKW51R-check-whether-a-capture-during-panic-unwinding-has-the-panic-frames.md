---
title: "Check whether a capture during panic unwinding has the panic frames below it on macOS"
kind: investigation
component: backend
impact: low
origin: review
tags: [logging, testing, gpui-rewrite]
---
# Check whether a capture during panic unwinding has the panic frames below it on macOS

The doc comment of `ANCHORS` in `crates/torchsnap-app/src/log.rs` states a
limit: a stack captured on a thread that unwinds a panic, through no `log`
frame (for example a `Drop` that writes a console record while the panic
unwinds), lies above that panic's `panic_with_hook`, so its trimmed stack
starts at the panic's site. Nobody has captured that case.

The opus reviewer of rw-anchor (2026-11-19) argued from the std sources
(`panic_unwind/src/gcc.rs:72`, `panicking.rs:886`) that on macOS the
unwinder's and the panic's frames are probably gone from the stack before
cleanup code runs, which would make the stated limit wrong. That reading is
not verified either.

## What to do

Capture the stack of a `Drop` that logs through the `log` macros and one
that logs through core's `console::Log` while a `panic!` unwinds through
`catch_unwind`, in a test build and in a release build, and compare the
frames with the `ANCHORS` limit text. Then either keep the text, correct
it, or pin the observed behaviour with a test.
