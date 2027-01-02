---
title: "Write one console record when a gadget's database took long to open instead of timed \"still running\" records"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, simplification, logging]
---
# Write one console record when a gadget's database took long to open instead of timed "still running" records

While a gadget's database opens, which is when its migrations run, the bridge arms a timer that writes "Ran the migrations of the gadget's database for N s so far" to the console after 2 seconds and then every 30 seconds, and a closing record when an open that ran that long ends. The timer jobs and the start thread share a small state machine so that no "still running" line can follow the closing one. The end of every open is recorded without the timers, so they add only the lines while the open runs.

## Finding

`crates/torchsnap-gadget-runtime/src/bridge/migration_watch.rs`: `MigrationNotices` (first delay, repeat interval, the timers to use), `MigrationWatch` with `MigrationNoticeState { done, armed, written }`, `MigrationWatchEnd` (a drop guard that cancels the armed timer), `arm`, `arm_locked`, `still_running` and `finish` with two closing texts (opened, stopped because Torchsnap quit). The struct doc explains the protocol: "the timer jobs and the start thread take turns under `state`: a job that fires after the open ended finds `done` and writes nothing ... and a job that is writing holds the closing record back until it is written." `with_migration_timers` (line 790) exists so tests can fire the timers by hand. The records are `Info` on the target `gadget.cap.sql`, so at the default level of the log file they reach the developer console only, and only while it collects.

Two other records cover the end of an open. The operation `gadget.database` (`open_database` in `bridge/start.rs`) records every open: at Debug when it worked or a quit stopped it, as an Error with its cause when it failed. `finish` also writes "Created the gadget's database at version N" or "Migrated the gadget's database from version N to M" after every open that migrated, however long it took.

## Why it is worth less than it costs

The case: somebody has the developer console open while a gadget migrates a large database for more than 2 seconds and wants to see, before it ends, that it is the migration that takes the time. A migration may run up to 5 minutes (`LONG_SQL_TIMEOUT`), so the wish is fair, but it serves a developer watching a console during a rare event. The gadget's card in Settings is what a user sees, and it does not show these records.

The cost is about 130 lines with a timer, a mutex-guarded hand-over between two threads, a drop guard and a test seam, in a file that already holds the whole start and stop protocol of a gadget.

## Proposal

Remove the timers, the state and the guard, and the closing records that only a long open writes. The `gadget.database` operation and the records about the migrated versions stay and say how the open ended.

Middle way: one more record at the start of every open that has migrations to run ("Running N migrations of <gadget>"). That tells the watcher what is going on without a timer.

What would be lost: the lines during a long migration. With the middle way, only the running count of seconds.

## Effort and risk

Small. `bridge/migration_watch.rs`, the tests that fire the migration timers, the developer guide if it describes the records.

## To assess

- Does the start record of the `gadget.compile` or enable operation already cover "the gadget is starting", so that a watcher is not left without any line during a long migration?

## Assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds (`MigrationNotices`, `MigrationWatch`, the drop guard, `with_migration_timers`). A failed open is recorded by the `gadget.database` operation, which stays.
- Preferred: the middle way (one record when migrations start, one when they end): a watcher during a five-minute migration then sees why the gadget is not up.
