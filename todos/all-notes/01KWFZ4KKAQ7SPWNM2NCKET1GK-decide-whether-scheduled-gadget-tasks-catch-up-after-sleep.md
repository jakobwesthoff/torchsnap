---
title: "Decide whether scheduled gadget tasks catch up after sleep"
kind: investigation
component: gadget-host
status: needs-discussion
impact: low
---
# Decide whether scheduled gadget tasks catch up after sleep

Scheduled gadget tasks that fall due while the host sleeps never run, and the scheduler logs nothing for them. Skip-and-wait fits the current retention cleanup, but a daily refresh on a laptop that is asleep at its fire time never runs at all. The policy is not written down, so the user has to decide it.

## Context
The scheduler loop snapshots future fire times and sleeps until
the earliest (`scheduler_loop` in `crates/torchsnap-gadget-runtime/src/bridge.rs`;
since R3, branch `rw-r3async`, a due task is queued on the gadget's
lane by `fire_task` as an `Event::Scheduled`). After the
machine wakes from sleep (or the process was suspended), the
loop re-queries `sched.after(&now)`, which by construction
returns only *future* fires. Every fire whose time passed while
asleep is skipped without a log line. The section comment above
`scheduler_loop` frames the re-query as handling "clock jumps,
laptop sleep/wake, and DST naturally", which is true for
correctness of the *next* fire but leaves the missed-fire policy
implicit.

One detail is not settled and decides what "skipped" means in
practice (reading on 2026-11-20, not run): the loop waits with
`tokio::time::sleep(delta)`, and tokio's timer runs on the monotonic
clock. If that clock stops while the Mac sleeps (Rust's `Instant` on
macOS reads `CLOCK_UPTIME_RAW`, which does), the fire snapshotted before
the sleep is not skipped but runs late, after the wake plus the rest of
its wait, and only the fires after it are skipped. A test with a fake
clock cannot show this; it needs a run across a real system sleep.

For the current workloads (retention cleanup) skip-and-wait is
probably right. For a task like "daily 04:00 data refresh" on a
laptop that is always asleep at 04:00, the task never runs at
all.

## Impact
Depends on future gadget task semantics; today only a
documentation gap. A gadget author cannot express "run when
possible if a fire was missed".

## Options
Decide and document the policy in the manifest docs ("fires
missed while the host was asleep are skipped"). If catch-up
semantics are ever wanted, an opt-in `catch-up = true` per task
that fires once on wake when the last-completed timestamp
predates the last scheduled fire would cover it (requires
persisting last-run times).
