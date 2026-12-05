---
title: "Use ManualTime instead of four hand-fired timers fakes in the tests"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, simplification]
---
# Use ManualTime instead of four hand-fired timers fakes in the tests

Four test files define their own fake of the `Timers` trait that queues jobs for the test to fire by hand (two named `ManualTimers`, two `HandTimers`). None records a cancellation. The shared fake the first version of this todo asked for now exists: `ManualTime` in `torchsnap-base` (`crates/torchsnap-base/src/recurring/manual_time.rs`, behind `test-support`). It records the delay of each armed job, hands out a `TimerCancel` that sets a flag, offers `fire_all`, `delays`, `armed`, `armed_live` and `cancelled`, and moves a wall clock with the jobs. The fifth copy, in `timer_set_tests.rs`, already uses it (commit `6f7705cd`, which moved the `Timers` trait and `TimerCancel` into `crates/torchsnap-base/src/recurring.rs`).

## Finding

The remaining fakes (checked against HEAD `bb1ea8eb`, 2026-12-03):

- `crates/torchsnap-gadget-runtime/src/runtime/lane_tests.rs` (line 370): `jobs: Mutex<Vec<(Duration, TimerJob)>>`, `after` returns `TimerCancel::none()`, helpers `delays` and `fire_all`. About 25 lines.
- `crates/torchsnap-gadget-host/src/search_refresh_tests.rs` (line 16): the same struct and helpers, with `expect("not poisoned")` instead of `unwrap()`. About 30 lines. The crate already depends on `torchsnap-base`, but only as a normal dependency without `test-support`.
- `crates/torchsnap-gadget-runtime/src/runtime/session_request_tests.rs` (`HandTimers`, line 82): the same struct and helpers once more under another name. About 30 lines.
- `crates/torchsnap-gadget-runtime/src/bridge_tests.rs` (`HandTimers`, line 6080): `jobs: Mutex<Vec<Box<dyn FnOnce() + Send>>>` without delays, and `fire` runs the oldest armed job and says whether there was one. About 30 lines.

`FakeClock` (`crates/torchsnap-gadget-runtime/src/runtime/clock.rs`, `#[cfg(any(test, feature = "test-support"))]`) is what the first three pair the timers with. `ManualTime` has a wall clock of its own, so a test that needs both must decide which clock the code under test reads.

## Why it is worth less than it costs

Each copy is small, so the cost is not lines but drift: the copies return `TimerCancel::none()`, so a lane or refresh-gate test cannot see that the code under test cancelled a timer, while the timer-set and recurring-work tests can. A test author picks whichever copy is near, and a bug that leaves a timer armed after cancel passes in the lane and refresh-gate tests.

## Proposal

Replace the four copies with `ManualTime`, which the runtime crate's dev-dependency already enables (`torchsnap-base` with `test-support`); the gadget-host crate needs the same dev-dependency line. The lane, session-request and refresh-gate tests may then add a check that a cancelled timer is cancelled where that matters, which is optional. `ManualTime` has no one-at-a-time `fire`, so the `bridge_tests.rs` copy either stays or `ManualTime` gains a method that fires the oldest armed job.

Alternative: leave the copies. They are test code, nobody outside sees them, and four is a small number.

What would break: nothing in product code. `ManualTime::fire_all` also moves both clocks by each job's delay, which a test that reads `FakeClock` next to it does not expect.

## Effort and risk

Small. Four test files and one `Cargo.toml` line; run the runtime's and gadget-host's tests.

## To assess

- Are four copies of 25 to 30 lines worth the switch, given that `ManualTime` brings a second clock into rigs that already have `FakeClock`?
- Should the lane and refresh-gate tests start checking cancellation once they can?

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- The `bridge_tests.rs` copy fires the oldest job, so the shared fake needs a one-at-a-time `fire` too, or that copy stays.
