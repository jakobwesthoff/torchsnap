---
title: "Share one argument parser for the test executables that bring their own main"
kind: refactor
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, simplification]
---
# Share one argument parser for the test executables that bring their own main

Three test executables run without libtest (`harness = false`) and so parse the arguments cargo and nextest pass them by hand. `torchsnap-platform` has a shared 86-line module for its two; `torchsnap-gadget-runtime`'s `trap_handler_signals` writes a second, smaller parser inline that handles neither `--exact` nor `--include-ignored`. One parser in `torchsnap-test-support` would serve all three, and any harness-less executable that follows.

## Finding

- `crates/torchsnap-platform/tests/harness/mod.rs` (86 lines): `Args::parse` reads `--list`, `--exact`, `--ignored`, `--include-ignored`, `--skip`, skips the values of `--test-threads`, `--format`, `--color`, `--logfile`, `-Z`, and `print_list` answers nextest's `--list --format terse`. Used by `tests/panel.rs` and `tests/appearance.rs` (both macOS-only, they need the main thread).
- `crates/torchsnap-gadget-runtime/tests/trap_handler_signals.rs`, `main` (lines 21 to 67): the same loop over the same flags, but no `--exact` (so `nextest run` with `--exact <name>` falls back to a substring match, which works only because there is one test), no `--include-ignored`, and its own output lines. macOS-only as well (it checks wasmtime's Mach trap handler).
- `crates/torchsnap-test-support/` already holds shared test helpers (`compile_cache`, `log_capture`, `read_only_dir`).

## Why it is worth less than it costs

The cost is small, about 45 duplicated lines, but the two copies already differ in what they accept. Each new harness-less executable (the story suite may become one if todo `01M8MJPHWKRPN3A5939GCAVZV6` splits it per story) would copy one of them. nextest's calling convention is the contract here, and it belongs in one place.

## Proposal

Move `torchsnap-platform/tests/harness/mod.rs` into `torchsnap-test-support` (for example `torchsnap_test_support::harness::Args`) and let `trap_handler_signals.rs` use it with one test name.

Alternative: the `libtest-mimic` crate (MIT or Apache-2.0; check the licence of the version that lands, per `CLAUDE.md`), which implements libtest's command line and output. It runs the tests on threads unless `--test-threads=1` is passed, and `trap_handler_signals` depends on no extra thread existing in the process, so it would have to force one thread; whether libtest-mimic then runs the test on the main thread needs checking before choosing it. The panel tests need the main thread for AppKit, the same question.

What would break: nothing on Linux, where all three are empty `main`s. On macOS the three executables must still list and run under nextest.

## Effort and risk

Small. One module moved, one inline parser replaced. Check on the Mac with `tools/nextest run -p torchsnap-platform -p torchsnap-gadget-runtime` that the three executables list and run their tests.

## To assess

- Shared module or `libtest-mimic`? The module has no dependency and no thread question; the crate removes the code entirely.
- Does the Mac todo `01M8EG6PGT2RKZMHCR8B1DE307-run-and-check-on-the-mac-what-the-work-on-linux-left-for-it.md` already cover running these three there?

## Also found by Fable

A different view on the third executable: `trap_handler_signals` may not need a parser at all, because the test itself can go. Its module doc says what it guards: "wasmtime 49 aborted the whole process on an interrupted wait (`mach_msg failed ...`, wasmtime issue 14393); from 50 on the wait resumes." `Cargo.lock` holds wasmtime 51.0.0 and `crates/torchsnap-gadget-runtime/Cargo.toml` asks for `51.0`. So the 150 lines test a fix that lives in the dependency, on macOS only, with an executable of their own that links wasmtime and a hand-written command line. It is a regression test for someone else's code.

What it costs to drop: if a later wasmtime broke the trap handler under SIGCHLD again, the command capability would abort the app on macOS and no test would say so first. That is the case to weigh. A comment at the wasmtime requirement ("not below 50: issue 14393") keeps the knowledge without the test.

If it goes, the shared parser has two users in one crate and can stay where it is, in `torchsnap-platform/tests/harness/`.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: small.
- Fable's view is stronger: `trap_handler_signals` guards a wasmtime bug fixed in 50 while the lock holds 51. Replace it by a comment at the wasmtime requirement (not below 50, issue 14393); the parser then has its two users in one crate and stays where it is. If Jakob wants the regression guard kept, move the parser to `torchsnap-test-support` instead.
