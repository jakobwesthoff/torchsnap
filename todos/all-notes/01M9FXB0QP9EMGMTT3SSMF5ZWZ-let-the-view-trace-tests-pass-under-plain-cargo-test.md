---
title: "Let the view trace tests pass under plain cargo test"
kind: bug
component: ui
impact: low
origin: request
tags: [testing, concurrency]
---
# Let the view trace tests pass under plain cargo test

Two launcher tests fail when the app's library tests run with plain `cargo test -p torchsnap-app --lib`, and pass under nextest, which the gates use (`just test`). Found on 2026-12-10 while checking a screenshot fix; the failure predates that change. Jakob asked on 2026-12-10 (asqr 01M9FWSVC20YTC46QJ6T83WBE7) for a fix that keeps to the project's complexity rule: nothing unnecessary, no line-saving at the cost of readability.

## Problem

`crates/torchsnap-app/src/view_trace.rs` keeps the steps of a gadget view's round trip in process-wide statics (`ENABLED`, `START`, `RING`), because the lane's forwarding task records from a thread without a reference to the launcher. Its module comment says that tests switching recording on share this state with every test of the process and therefore run under nextest, one process per test. libtest runs the tests of one binary on several threads in one process, so `an_open_and_a_query_record_their_steps_in_order` and `nothing_is_recorded_while_the_control_channel_is_off` in `crates/torchsnap-app/src/windows/launcher/view_session_tests.rs` see each other's steps and the `set_enabled` switch of the other.

## Impact

Anyone running `cargo test` instead of `just test` gets two red tests that say nothing about their change.

## Suggested fix

Make the tests independent of each other in one process with the least machinery, for example by serializing the tests that touch the trace, or by having each test read only the steps of its own run. Keep the production path as it is (one relaxed atomic load at a stamp site while recording is off).
