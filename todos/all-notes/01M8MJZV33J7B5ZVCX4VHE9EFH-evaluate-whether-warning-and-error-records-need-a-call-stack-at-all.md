---
title: "Evaluate whether warning and error records need a call stack at all"
kind: investigation
component: backend
status: needs-discussion
horizon: someday
origin: review
tags: [gpui-rewrite, review-2026-11-29, simplification, logging]
---
# Evaluate whether warning and error records need a call stack at all

Every warn and error record captures the call stack of the code that logged it, for the dev console and for the log file. Jakob decided on 2026-11-30 to keep the stacks for now and to evaluate in the future whether they are needed at all. Because capturing and resolving stacks is slow and takes a process-wide lock, the capture is surrounded by five separate limits and a lazy resolution scheme. The errors themselves already say where they come from: the project's rule is a `.context()` before every `?`, so an error's chain names the steps. The stacks repeat that in a form that, in a release build, has function names and no source positions.

## Finding

The mechanism, as ADR 0040 ("Details and stacks", lines 192-226) records it and the code implements it:

- `crates/torchsnap-base/src/console/stack.rs` (204 lines, tests 124): `Stack` holds an unresolved `Backtrace` and resolves on first read; `RESOLVING` counts resolving threads so that no capture starts while one resolves (std has one lock for both); `SecondWindow` and `CaptureBudget` allow 20 error captures and 5 warn captures per second per writer.
- `crates/torchsnap-base/src/console/detail.rs` (121 lines): lazy details, of which the stack is the only lazy one.
- `crates/torchsnap-app/src/file_log.rs:436-580`: `StackBudget` with two `Share`s (960 KiB of error stack text and 320 KiB of warn stack text per 60 s), `Admit` with a "say it once" state, `append_stacked`, a `Resolver` on the writer thread; frames cut to 40 frames and 8 KiB.
- `crates/torchsnap-app/src/log.rs`: the rules for which record captures when (console on, file takes it, about a gadget or not, `torchsnap*` target or dependency), 24 lines naming the stack types; `log_tests.rs` mentions stacks 241 times, `file_log_tests.rs` 57 times, `collector_tests.rs` 55 times.
- The ADR itself notes two weaknesses: "a resolution that starts between that check and the capture still makes the capturing thread wait for the lock", and "a release build has no debug info, so a stack has function names and no source positions".

## Why it is worth less than it costs

The case served: a warning or error whose message and error chain do not tell where it was written, read by a developer in the console or in a user's log file. With messages written as the project's rules ask (context on every propagation, console records with a target such as `gadget.compile`), that is rare, and `rg` on the message text finds the line.

The cost is one of the larger pieces of the logging code: a capture on the logging thread (possibly the main thread) for each warn and error, five limits to keep that capture harmless (two per-second budgets, the resolving check, two per-window byte budgets), a writer thread that resolves symbols, and several hundred lines of tests for the interplay. The log file grows by up to 8 KiB per line, which is what made the file's separate byte budgets necessary.

## What dropping them would remove

Records carry no stack. Remove `Stack`, `CaptureBudget`, `SecondWindow`, the lazy kind of `Detail`, `StackBudget`, the resolver of the writer thread and the capture rules in `log.rs`. A panic keeps its backtrace through the crash path (`crates/torchsnap-app/src/crash.rs`, `torchsnap_base::panics`), which is where a stack is the only information.

Middle way: keep stacks in the dev console only, for errors only. That keeps the capture and the lazy resolution and drops everything file-related (`StackBudget`, the writer's resolver, the file capture rules, the warn budget).

What would be lost: for an error with a poor message, the function names of its call path. The fix for such an error is a better message.

## Effort if they go

Medium, removal only. the `console` module of `torchsnap-base` (stack, detail, collector, log), the app's `log.rs` and `file_log.rs`, the console window's detail chips and expanding rows, ADR 0040 (amendment), the tests named above. No behaviour a user of the launcher sees.

## Open questions

- Has a stack in the console or the log file helped find a bug so far? If so, which kind of record was it, and would the middle way have covered it?
- The stack is the only detail a record carries in production (`Detail::text_named` is used by tests only, read 2026-12-26). If stacks go, does the whole detail list go with them, including the console rows that expand to show it (`fafcba3ef`), or does the list stay for details to come?

## Decisions

- Jakob, asqr round 96, 2026-11-30: keep the call stacks on records for now; evaluate in the future whether they are needed at all.

## Revisit when

A session looks at the logging code again (the console's per-gadget bounds, the log file rotation), or someone has a record of whether a stack in the console or the log file ever helped find a bug. The questions above are then the agenda.

Found by Fable in the review of 2026-11-29 (simplification).
