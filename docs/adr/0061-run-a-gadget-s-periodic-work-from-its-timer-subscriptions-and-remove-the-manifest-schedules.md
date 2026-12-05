# 61. Run a gadget's periodic work from its timer subscriptions and remove the manifest schedules

Date: 2026-12-03

## Status

Accepted

Amends [9. Make the gadget id the one identifier of a gadget and share the manifest rules between the host and the SDK's test harness](0009-make-the-gadget-id-the-one-identifier-of-a-gadget-and-share-the-manifest-rules-between-the-host-and-the-sdk-s-test-harness.md)

Amends [12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off](0012-let-the-host-own-a-gadget-s-enable-state-show-a-failed-start-and-turn-a-crashed-gadget-off.md)

Amends [16. Give the gadget API its shape, schedule gadget work from the manifest and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-schedule-gadget-work-from-the-manifest-and-name-the-manifest-ids-and-permissions.md)

Amends [37. Collect flat log records only while the dev console is enabled](0037-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amended by [63. Run all recurring work on one service that spreads it over the wall clock](0063-run-all-recurring-work-on-one-service-that-spreads-it-over-the-wall-clock.md)

## Context

A gadget had two ways to get called periodically. A timer in its code,
`Sub::every(key, interval, msg)` in `Gadget::subscriptions`, ticks the gadget
at gadget scope and is run by the lane's timer set. A `[schedules.<id>]` table
in the manifest, with a 5-field cron expression, was run by a scheduler task
per gadget in the bridge and reached `update` as the event `scheduled(id)`
(ADR 16). The two schedules in the repository were plain intervals: the
calculator's retention cleanup every 30 minutes and the template's heartbeat
every 5 minutes.

The cron path cost a second timing mechanism with its own task and stop
protocol, a parser crate in two crates, a manifest table with its validation
and error texts, one more event kind and the console thread `task:<name>`.
What cron says and an interval does not is a point on the wall clock. A gadget
runs only while Torchsnap runs and the gadget is on, and a missed fire is not
made up, so no gadget could rely on such a point.

## Decision

The manifest has no `[schedules]` table. A gadget does periodic work with a
timer in `Gadget::subscriptions`, for example
`Sub::every("retention-cleanup", Duration::from_secs(30 * 60), Command::CleanUp)`,
and handles the message in `update`. The first tick comes one interval after
the gadget starts. A gadget that wants a time of day computes the interval to
the next occurrence itself and returns the subscription again after each tick,
or asks for `start-sleep`.

A test (`a_gadget_scope_timer_keeps_ticking_with_no_view_open_and_no_launcher`)
shows that a gadget-scope timer ticks repeatedly with no view session open and
no launcher or window in the rig: the lane keeps the subscriptions after each
call and the timer set fires them.

The event `scheduled(string)` is gone from the WIT `gadget-event` variant, from
`GadgetEvent` of the SDK, from the lane's `Event` and from the SDK's `Entry`.
The bridge's scheduler (`spawn_scheduler`, `scheduler_loop`, `fire_task`) and
the `cron` dependency of `gadget-manifest` and `torchsnap-gadget-runtime` are
removed, and so is the `chrono` dependency of the runtime, which only the
scheduler used.

A manifest with a `[schedules]` table is refused, like one with `[[tasks]]`
(ADR 9), with the text "`[schedules]` and `[[tasks]]` are gone from the
manifest: a gadget does periodic work with `Sub::every` in its
`subscriptions`". The parser ignores keys of the root it does not know and
lists them as unknown keys, so an ignored `[schedules]` would load with a
warning and never run. A gadget for another API is judged by its header alone,
so its `[schedules]` table is not refused.

A timer's call keeps the thread `timer:<key>` of ADR 37. The thread kind
`task`, the record `gadget.task` and the event text `scheduled <id>` are gone.
A tick that fails is the warning of the lane that names the timer, as before.

## Consequences

- The WIT change belongs to the unreleased 0.12. The released copy in
  `gadgets/released-api` is 0.10, so the change is a hard cut across minors
  that needs no accepted break (ADR 26). The fixtures and the bundled gadgets
  are rebuilt, and the fixtures' sources lose their `scheduled` arm.
- Gadget authors who used `[schedules]` move to `Sub::every`. A schedule's
  interval is counted from the start of the gadget, not from the wall clock.
- The teardown of a crashed gadget has no scheduler to stop. Its lane's close
  stops the timers (ADR 12).
- The three todos about cron semantics (the weekday numbering, the shared cron
  normalization and the catch-up after sleep) lose their subject.
