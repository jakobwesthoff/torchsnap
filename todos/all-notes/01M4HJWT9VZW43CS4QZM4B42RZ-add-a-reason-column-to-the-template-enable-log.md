---
title: "Add a reason column to the template enable_log"
kind: improvement
component: gadget-host
impact: low
origin: review
tags: [error-handling]
---
# Add a reason column to the template enable_log

A gadget-author developer-experience item surfaced by the post-migration validation review of 2026-04-08 (seven parallel review agents covering D1-D6 and the calculator port). The critical and important findings of that review were fixed in 11 follow-up commits. This item is lower-priority polish that was deliberately deferred and does not block current functionality. It keeps the original review section number so back-references stay intact. The review's second item (#31, a hint at POSIX equivalents for `@daily` cron macros) is moot: the manifest has no cron schedules any more.

## #30: Template `enable_log` table mixes three event types

**Where:** `gadgets/com-example-template/migrations/001_init.sql` and `gadgets/com-example-template/src/lib.rs` (`Gadget::start` and the heartbeat timer, `Sub::every("heartbeat", HEARTBEAT_INTERVAL, Command::Heartbeat)` in `subscriptions`, every 5 minutes, which arrives as `GadgetEvent::Msg(Command::Heartbeat)` in `update`), and the "Add a row" button of the settings page's view (`Command::AddRow`). Checked 2026-12-26.

**The thing:** the `enable_log` table is written from three places: `start`, the heartbeat timer and the "Add a row" button. No column tells the event types apart. Gadget authors reading the demo see a table called `enable_log` holding all three kinds of events and get confused.

**Fix:** add a `reason TEXT NOT NULL DEFAULT 'enable'` column to the migration. The `start` insert keeps the default, the heartbeat timer inserts with `reason = 'heartbeat'` and the button with `reason = 'button'`. The stats reply (today one row, "Rows in enable_log", from `logged_rows`) can then show one count per type with `SELECT COUNT(*) FROM enable_log WHERE reason = ?`, and the template's tests (`the_heartbeat_timer_records_another_row` and the stats test) check each count. The doc comment of `logged_rows` names only `start` and the heartbeat; correct it in the same change.

This is a small but pedagogically valuable change. It shows gadget authors the right pattern for multi-event log tables instead of teaching them to mix unrelated events into one undifferentiated table.

**Migration concern:** the template is a greenfield example with no production databases, so this can be a destructive edit to `001_init.sql` rather than a `002_*.sql` add-column migration. Real gadget authors should add a new migration file for production schemas, and the template should call this out in a comment.
