---
title: "Reproduce and fix the two tests that fail under some GPUI seeds"
kind: bug
component: ui
horizon: next
origin: review
tags: [gpui-rewrite, testing, concurrency]
---
# Reproduce and fix the two tests that fail under some GPUI seeds

A sweep with GPUI's randomised scheduler (`ITERATIONS=30` on the app's
lib tests, 2026-11-25, by the agent of the test-hooks item) showed two
tests that fail for some seeds. Both fail the same way on
gpui-rewrite before that item's change, so they are not caused by it:

- `models::settings::tests::a_lag_clears_what_the_running_drain_awaits`
  fails with seed 1. It also depends on the number of executor turns
  between a job and the model seeing its result: an extra task hop made
  it fail at seed 0 (`left: ["k","k","k"] right: ["k"]`,
  `models/settings_tests.rs:440`).
- `windows::launcher::inline_tests::after_down_the_slot_keys_run_the_row`
  fails with seed 3.

Not known yet whether the test or the code is wrong.

## Goal

Reproduce each by its seed (`SEED=<n>` with GPUI's test harness), find
the cause, and fix the test or the code. A code fix starts with the
failing seed as the red test. Afterwards an `ITERATIONS=30` sweep of the
app lib tests is green.

Jakob, 2026-11-25 (asqr 01M88ZFENNXC4FTJ1MHG5MH9XY): file it and take it
into the current round's list and work on it.
