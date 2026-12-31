# 56. Run a gadget's periodic work from its timer subscriptions on one service that spreads all recurring work over the wall clock

Date: 2026-12-03

## Status

Accepted

Amends [7. Use keyboard-first interaction model with frecency ranking](0007-use-keyboard-first-interaction-model-with-frecency-ranking.md)

Amends [9. Make the gadget id the one identifier of a gadget and share the manifest rules between the host and the SDK's test harness](0009-make-the-gadget-id-the-one-identifier-of-a-gadget-and-share-the-manifest-rules-between-the-host-and-the-sdk-s-test-harness.md)

Amends [12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off](0012-let-the-host-own-a-gadget-s-enable-state-show-a-failed-start-and-turn-a-crashed-gadget-off.md)

Amends [16. Give the gadget API its shape and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-and-name-the-manifest-ids-and-permissions.md)

Amends [37. Collect flat log records only while the dev console is enabled](0037-collect-flat-log-records-only-while-the-dev-console-is-enabled.md)

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amended by [122. Write the clipboard history as a WASM gadget that starts empty](0122-write-the-clipboard-history-as-a-wasm-gadget-that-starts-empty.md): the clipboard history deletes expired copies from a gadget timer, and the host has no job for it.

## Context

A gadget had two ways to get called periodically. A timer in its code,
`Sub::every(key, interval, msg)` in `Gadget::subscriptions`, ticks the gadget
at gadget scope and is run by the lane's timer set. A `[schedules.<id>]` table
in the manifest, with a 5-field cron expression, was run by a scheduler task
per gadget in the bridge and reached `update` as the event `scheduled(id)`.
The two schedules in the repository were plain intervals: the calculator's
retention cleanup every 30 minutes and the template's heartbeat every 5
minutes.

The cron path cost a second timing mechanism with its own task and stop
protocol, a parser crate in two crates, a manifest table with its validation
and error texts, one more event kind and a console thread of its own.
What cron says and an interval does not is a point on the wall clock. A gadget
runs only while Torchsnap runs and the gadget is on, and a missed fire is not
made up, so no gadget could rely on such a point.

Three kinds of code ran recurring work, each with its own clock. The lane's
timer set slept on the monotonic clock for each gadget timer, from the moment
the timer list was first applied. The clipboard history and the website
metadata cache each had a thread that ran its cleanup at start and then every
30 minutes on a `Condvar` wait. The frecency store swept events older than 90
days once, when it was opened, and never again in an app that ran for weeks.

Everything with the same interval ran together. Gadgets started at launch
ticked within milliseconds of each other, and the clipboard and website
metadata threads both ran at start and every 30 minutes. The monotonic clock
of a Mac stops while it sleeps, so a timer counted the awake time only and
work that was due while the Mac slept ran late by the length of the sleep.

## Decision

### Periodic work of a gadget

The manifest has no `[schedules]` table. A gadget does periodic work with a
timer in `Gadget::subscriptions`, for example
`Sub::every("retention-cleanup", Duration::from_secs(30 * 60), Command::CleanUp)`,
and handles the message in `update`. A gadget that wants a time of day
computes the interval to the next occurrence itself and returns the
subscription again after each tick, or asks for `start-sleep`.

A test (`a_gadget_scope_timer_keeps_ticking_with_no_view_open_and_no_launcher`)
shows that a gadget-scope timer ticks repeatedly with no view session open and
no launcher or window in the rig: the lane keeps the subscriptions after each
call and the timer set fires them.

The WIT `gadget-event` variant, `GadgetEvent` of the SDK, the lane's `Event`
and the SDK's `Entry` have no `scheduled` event. The bridge runs no
scheduler, and neither `gadget-manifest` nor `torchsnap-gadget-runtime`
depends on `cron`.

A manifest with a `[schedules]` table is refused, like one with `[[tasks]]`
(ADR 9), with the text "`[schedules]` and `[[tasks]]` are gone from the
manifest: a gadget does periodic work with `Sub::every` in its
`subscriptions`". The parser ignores keys of the root it does not know and
lists them as unknown keys, so an ignored `[schedules]` would load with a
warning and never run. A gadget for another API is judged by its header alone,
so its `[schedules]` table is not refused.

A timer's call keeps the thread `timer:<key>` of ADR 37. A tick that fails is
the warning of the lane that names the timer.

### One service for all recurring work

All recurring work runs on one service, `RecurringWork` in `torchsnap-base`
(`recurring`). The gadgets' timers and the host's own jobs are its clients.

A recurring run happens on fixed points of the wall clock, `k * interval +
offset`. The offset is a hash of the work's identity, spread over `[0,
interval)`. The identity of a gadget timer is the gadget id and the timer key,
that of a host job is its name. Nothing is drawn at random and nothing is
stored: the same identity has the same offset after every restart, and
different identities spread out. The function is `next_run_of(interval,
identity, now)`. The hash is FNV-1a with 64 bits over the bytes of the
identity, finished with the mixing steps of splitmix64. Both are written out
in the crate because `DefaultHasher` may change between Rust versions and
platforms.

A job may ask for a first run soon after its start, in a window of 1 to 10
minutes cut to the interval. A second hash of the identity places it in the
window, so start runs do not coincide either.

The slots hang on the wall clock, and the service waits for one in hops of at
most 60 seconds that look at the wall clock again. A Mac that slept through a
slot runs the work once, at the first hop after it woke, and arms the first
slot after that, so missed slots do not run in a burst. A wall clock that was
set back by more than an interval re-arms to the next slot of the new time.

A timer that has to match the clock asks to be exact. An exact timer waits
one interval on the monotonic clock from the moment it was armed and has no
offset.

`Sub::every` spreads by default. `.soon_after_start()` adds the early first
run and `.exactly()` selects the exact timer. The WIT record `timer` has a
field `placement` of the enum `timer-placement` (`spread`,
`spread-soon-after-start`, `exactly`), and the view subscription of the host
API carries the same value. The host computes the slot, the gadget draws
nothing.

The lane's timer set does not sleep by itself. It registers each timer with
the service under the gadget id and the timer key, and dropping the
registration ends the timer. A host job registers with a name, an interval and
a function:

- the clipboard history's retention cleanup, every 30 minutes with a first run
  soon after start. A change of `retention_days` still deletes the expired
  entries at once;
- the website metadata cache's eviction, every 30 minutes with a first run
  soon after start;
- frecency's age sweep, every 30 minutes on its slot. The sweep of `open`
  covers the start.

The calculator's retention cleanup has a first run soon after start and runs
`VACUUM` after a cleanup that deleted 500 rows or more. The template has a
second timer that keeps the newest 100 rows of `enable_log`.

## Consequences

- The teardown of a crashed gadget has no scheduler to stop. Its lane's close
  stops the timers (ADR 12).
- Timers of different gadgets and the host's jobs do not run together, and a
  sleep does not postpone a slot by its length. A gadget's `every` timer ticks
  at a place that is stable across restarts but not at "one interval after
  the start"; a gadget that needs that phase asks for `.exactly()`. The docs
  say when that is needed: displays that must match the clock and short polls
  in an open view.
- A gadget timer fires on the thread of the timers, which is a worker of the
  host's runtime, and only posts a tick to the lane. A host job blocks (SQL,
  file deletes), so the service runs it through `Timers::run_blocking`, which
  the host's runtime moves to its blocking pool, and the timer thread arms the
  next slot at once. A run that is still going when the next slot comes does
  not hold it back: both run, as the jobs are idempotent deletes. The same
  can happen after a first run soon after the start, when the regular slot
  falls a few minutes later: the job runs twice in a short time.
- A host job has no thread of its own. Disabling the clipboard history or
  tearing down the website metadata service drops the registration, and a
  fire that is already armed does nothing.
- The service takes its timers and clock from the `Timers` trait, so tests
  move time by hand (`ManualTime`) and never wait.
