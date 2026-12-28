---
title: "Write one console record when a gadget's database took long to open instead of timed \"still running\" records"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, logging]
---
# Write one console record when a gadget's database took long to open instead of timed "still running" records

While a gadget's database opens, which is when its migrations run, the bridge arms a timer that writes "its migrations have run for N s" to the console after 2 seconds and then every 30 seconds, and a closing record when the open ends. The timer jobs and the start thread share a small state machine so that no "still running" line can follow the closing one. One record at the end, written only when the open took long, tells the same story.

## Finding

`crates/torchsnap-gadget-runtime/src/bridge/migration_watch.rs`: `MigrationNotices` (first delay, repeat interval, the timers to use), `MigrationWatch` with `MigrationNoticeState { done, armed, written }`, `MigrationWatchEnd` (a drop guard that cancels the armed timer), `arm`, `arm_locked`, `still_running` and `finish` with three closing texts (opened, stopped because the gadget was turned off, failed). The struct doc explains the protocol: "the timer jobs and the start thread take turns under `state`: a job that fires after the open ended finds `done` and writes nothing ... and a job that is writing holds the closing record back until it is written." `with_migration_timers` (line 790) exists so tests can fire the timers by hand. The records are `Info` on the target `gadget.cap.sql`, so they reach the developer console only, and only while it collects.

## Why it is worth less than it costs

The case: somebody has the developer console open while a gadget migrates a large database for more than 2 seconds and wants to see, before it ends, that it is the migration that takes the time. A migration may run up to 5 minutes (`LONG_SQL_TIMEOUT`), so the wish is fair, but it serves a developer watching a console during a rare event. The gadget's card in Settings is what a user sees, and it does not show these records.

The cost is about 130 lines with a timer, a mutex-guarded hand-over between two threads, a drop guard and a test seam, in a file that already holds the whole start and stop protocol of a gadget.

## Proposal

Measure the open. When it took longer than 2 seconds, write the closing record that exists today (opened after N s, stopped after N s, failed after N s). No timers, no state, no guard. A failed open keeps its warning whatever it took.

Middle way: one record at the start of every open that has migrations to run ("Running N migrations of <gadget>"), and the closing record. That tells the watcher what is going on without a timer.

What would be lost: the lines during a long migration. With the middle way, only the running count of seconds.

## Effort and risk

Small. `bridge/migration_watch.rs`, the tests that fire the migration timers, the developer guide if it describes the records.

## To assess

- Does the start record of the `gadget.compile` or enable operation already cover "the gadget is starting", so that a watcher is not left without any line during a long migration?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds (`MigrationNotices`, `MigrationWatch`, the drop guard, `with_migration_timers`). One correction from the check: today `finish` writes nothing for a quick failed open, so the proposal's "a failed open keeps its warning whatever it took" is new behaviour unless the failure is logged elsewhere; check that and keep whatever already logs the failure.
- I would take the middle way (one record when migrations start, one when they end): a watcher during a five-minute migration then sees why the gadget is not up.
