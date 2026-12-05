---
title: "Drop the cron schedules of the manifest, since a gadget's timer subscription already does periodic work"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, api-design]
---
# Drop the cron schedules of the manifest, since a gadget's timer subscription already does periodic work

A gadget has two ways to get called periodically: a timer subscription it declares in code (`Sub::every(key, interval, msg)`), and a `[schedules.<id>]` table in its manifest with a cron expression that the host's scheduler task fires as a `Scheduled` event. The two schedules in the repository are plain intervals (`*/30 * * * *` and `*/5 * * * *`). The cron path brings a parser crate into two crates, a scheduler loop per gadget, an event kind and three open todos about cron semantics.

## Finding

- Manifest: `gadgets/gadget-manifest/src/schedules.rs` (108 lines, `schedules_tests.rs`): `ScheduleDef { cron }`, the 5-field check ("sub-minute scheduling and 6/7-field Quartz syntax are not supported"), `parse_cron_schedule`. `cron = "0.17"` is a dependency of `gadgets/gadget-manifest/Cargo.toml` and of `crates/torchsnap-gadget-runtime/Cargo.toml`.
- Runtime: `crates/torchsnap-gadget-runtime/src/bridge.rs:1016-1188`: `spawn_scheduler` (with a lock-order rule against a crash during `enable`), `stop_scheduler` with a cooperative shutdown flag beside the abort, `scheduler_loop` (snapshot the next fire of every schedule, sleep, fire the ones that matched, check the flag before each), `fire_task`; `ParsedTask`, `parsed_tasks`, `scheduler_handle` and `scheduler_shutdown` on the bridge and its slot. `bridge_tests.rs` names schedules or cron 40 times.
- The event: `Event::Scheduled` in the lane (`runtime/lane.rs:68`), `scheduled` in the WIT's gadget events, `GadgetEvent::Scheduled` in the SDK, the SDK test harness's manifest check.
- Users: `gadgets/calculator/manifest.toml:27-28` (`retention-cleanup`, every 30 minutes) and `gadgets/template/manifest.toml:32-33` (`heartbeat`, every 5 minutes).
- The other mechanism: a gadget's `subscriptions` with `Sub::every` (`gadgets/gadget-ui/src/sub.rs:125-139`), run by `crates/torchsnap-gadget-runtime/src/timer_set.rs` for the gadget scope and for views. The calculator already declares subscriptions.
- Open todos that exist only for cron: `01KWFZ4KKAQ7SPWNM2NCKET1G5-task-schedules-read-the-weekday-field-with-quartz-numbering-instead-of.md` (a bug), `01KWFZ4KKAQ7SPWNM2NCKET1GH-share-cron-normalization-between-the-bridge-and-manifest-validator.md`, `01KWFZ4KKAQ7SPWNM2NCKET1GK-decide-whether-scheduled-gadget-tasks-catch-up-after-sleep.md`.

## Why it is worth less than it costs

What cron can say and an interval cannot is a point on the wall clock: "at 03:00", "on Mondays". A gadget runs only while Torchsnap runs and the gadget is on, and a missed fire is not caught up, so a wall-clock promise is weak anyway. No gadget asks for one. For "every N minutes" the subscription is the simpler tool, and the gadget decides it in code next to the handler.

The cost: a second timing mechanism with its own task, its own stop protocol and its own failure modes, a dependency whose weekday numbering already produced a bug todo, a manifest table with validation and error texts, and one more event kind for every gadget author to learn.

## Proposal

Remove `[schedules]` from the manifest, the scheduler from the bridge, `Scheduled` from the lane, the WIT and the SDK, and the `cron` dependency from both crates. The calculator's retention cleanup and the template's heartbeat become `Sub::every` subscriptions of the gadget scope. The three cron todos close.

If a wall-clock schedule is ever needed, a gadget can compute the delay to its next point itself and ask for `start-sleep`, which exists.

What would be lost: declaring periodic work in the manifest, where an install review could show it (does it?), and wall-clock alignment.

## Effort and risk

Medium. A WIT change (a hard cut before 1.0, ADR 0096 [evolve the gadget interfaces additively; before 1.0 a new minor is a hard cut]), `gadget-manifest`, `bridge.rs` and its tests, the SDK and its harness, two gadgets, the developer guide, the released API copy. To check first: that a gadget-scope timer keeps firing while no view is open and the launcher is hidden, and what the longest interval is that the timer set accepts.

## To assess

- Does a gadget-scope subscription fire with the launcher closed, as a schedule does? If not, that is the gap to close first.
- Is "runs at a time of day" a feature Jakob wants to offer gadget authors?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium. WIT change of 0.12.
- Holds (schedules.rs, `cron = "0.17"` twice, the scheduler in bridge.rs, `Event::Scheduled`, the two `*/30` and `*/5` users).
- Check first, as the todo says: a gadget-scope `Sub::every` keeps firing with the launcher hidden and no view open, and the longest interval the timer set accepts. If either fails, that gap is the first task.
- Closes 01KWFZ4KKAQ7SPWNM2NCKET1G5, 01KWFZ4KKAQ7SPWNM2NCKET1GH and 01KWFZ4KKAQ7SPWNM2NCKET1GK. Batch with the other WIT changes before the 0.12 snapshot.
