---
title: "Count a gadget call's time limit in wall time and drop the compute budget with its ceiling"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, security]
---
# Count a gadget call's time limit in wall time and drop the compute budget with its ceiling

Found in the simplification review of 2026-11-29. A guest call has a time limit that counts only guest compute, a ceiling of limit plus 30 s that counts wall time, and guards that credit the time spent waiting in a few host imports to the first and charge it to the second. Only two kinds of import wait at all (WASI `poll`/`pollable.block` and the three `opener` calls), and network requests, commands and lookups already run outside the call. One wall-clock deadline per call, at the limits that exist today, would stop the same hung calls with one clock instead of two.

## Finding

- `crates/torchsnap-gadget-runtime/src/runtime/epoch.rs`, `CallBudget`: `HostWaits` (time, nesting depth, entry instant), `host_wait()` and the `HostWait` guard, `enter_wait`/`leave_wait`, `ceiling`, `stopped_at_ceiling`, `mark_ceiling_reached`, `guest_time_left`, `ceiling_deadline`, `remaining_ceiling`, and `verdict`, which computes guest time as elapsed minus waits and stops at whichever of limit and ceiling comes first.
- `runtime/limits.rs`: `GuestLimits::host_allowance` (30 s).
- `runtime/host/sql.rs` (around 100-130 and 210): a statement's deadline is the minimum of guest time left and ceiling left, with `ends_at_ceiling` to pick the message.
- `runtime/host/opener.rs`: `open_limit` takes the ceiling deadline, `opened` tells a ceiling stop from a turn-off, three `host_wait` guards.
- `runtime/wasi_bounds.rs`: `wait_within_ceiling` with a `host_wait` guard and `mark_ceiling_reached`.
- `runtime/instance.rs`, `bound_hit`: a separate message "ran longer than {ceiling} in all, time in calls to the host included" beside "ran longer than its time limit".
- Tests: about 50 mentions in `epoch_tests.rs`, 21 in `bounds_tests.rs`, 17 in `host/sql_tests.rs`, 13 in `host/opener_tests.rs`, a few more elsewhere.
- ADR 0098 (bound what a gadget guest may use), "Time in the host" (lines 65-78) and the ceiling parts of "SQL" (102-103) and of the command-timeout text around line 443.

## Why it is worth less than it costs

The distinction serves a call that spends a large share of a 60 s or 120 s limit sleeping in WASI or waiting for `/usr/bin/open`, and should not be stopped for it. A search or a view call that sleeps for tens of seconds is hung from the user's point of view, and the slow-call report (wall time, 2 s and 10 s) already treats it as such. `open(1)` returns in well under a second. Everything that really waits long (HTTP, commands, website lookups) goes through the `requests` imports and costs the call nothing (ADR 0098 (bound what a gadget guest may use)). So the compute clock protects almost nothing that the wall clock would not.

The cost: two clocks with a nesting counter shared through an `Arc<Mutex<_>>` between the budget and the guards, every waiting import has to remember its guard, every deadline consumer (SQL, opener, WASI) has to pick the earlier of two deadlines and record which one it was, two stop messages, and the tests for each combination.

## Proposal

One deadline per call: `started + limit(class)`, wall time, read by the epoch callback, the SQL statement deadline, the opener and the WASI waits. Remove `HostWaits`, `HostWait`, `host_allowance`, the ceiling fields and methods and the ceiling message. Keep the per-class limits (60 s, 120 s, 2 s), the abort signal and the slow-call report. Depends on how the FTS5 rebuild grant is decided (its credit extends the ceiling today); without the grant this is a pure removal.

Alternative: keep compute time but drop the ceiling by giving the waiting imports a fixed own timeout (open: a few seconds; WASI sleep: refuse sleeps longer than the time left). That keeps more of the model and removes less.

What is lost: a gadget that sleeps inside a call, for example to poll something, gets less time than today (60 s wall time instead of 60 s compute plus up to 30 s waiting). Gadget authors are told to use timers and requests for that already.

## Effort and risk

Medium. The epoch and SQL deadline code is subtle; the tests in `epoch_tests.rs`, `bounds_tests.rs`, `host/sql_tests.rs`, `host/opener_tests.rs` and `wasi_bounds_tests.rs` need rewriting, not just deleting. Check ADR 0098 (bound what a gadget guest may use; amend with a new ADR) and `docs/api/gadget-development.md` where they describe the limit.

## To assess

- Does any bundled gadget sleep inside a call or open several URLs in one call? (A quick `rg 'thread::sleep|std::thread::sleep' gadgets/` before deciding.)
- Wall time for all classes, or keep compute time only for the Long class?
- Do it together with the removal of the FTS5 rebuild grant (`01M8MJT3Y688KH5G496MWAFRZJ-remove-the-separate-time-budget-for-an-fts5-rebuild-inside-a-gadget-call.md`), since both touch `CallBudget::verdict`?

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium (the epoch and SQL deadline tests need rewriting, not only deleting).
- Holds: `HostWaits`, the guards, `host_allowance` (30 s), `wait_within_ceiling` and the two messages exist as cited; `rg thread::sleep gadgets/` finds nothing, so no bundled gadget sleeps in a call.
- Depends on 01M8MJT3Y6 (its credit feeds the ceiling); do it right after. 01M8MM3WS4 (NSWorkspace) then removes the opener's wait as well, so do this before that one.
- Amend ADR 0098 (Time in the host).

## Relations

- Relates to: [Remove the separate time budget for an FTS5 rebuild inside a gadget call](01M8MJT3Y688KH5G496MWAFRZJ-remove-the-separate-time-budget-for-an-fts5-rebuild-inside-a-gadget-call.md), both change `CallBudget`

Found by Opus in the review of 2026-11-29 (simplification).
