---
title: "Keep one hand-fired timers fake beside FakeClock instead of five copies"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, simplification]
---
# Keep one hand-fired timers fake beside FakeClock instead of five copies

Five test files define their own fake of the runtime's `Timers` trait that queues jobs for the test to fire by hand (three named `ManualTimers`, two `HandTimers`). Three are line-for-line the same, the fourth is a superset that also records cancellation, the fifth fires one job at a time. The clock they run against, `FakeClock`, already lives once in the runtime behind `test-support`, so the timers fake can sit beside it.

## Finding

The trait is `Timers` in `crates/torchsnap-gadget-runtime/src/runtime/lane.rs` (line 175). Its fakes:

- `crates/torchsnap-gadget-runtime/src/runtime/lane_tests.rs` (line 350): `jobs: Mutex<Vec<(Duration, TimerJob)>>`, `after` returns `TimerCancel::none()`, helpers `delays` and `fire_all`. About 25 lines.
- `crates/torchsnap-gadget-host/src/search_refresh_tests.rs` (line 16): the same struct, the same two helpers, with `expect("not poisoned")` instead of `unwrap()`. About 30 lines.
- `crates/torchsnap-gadget-runtime/src/runtime/session_request_tests.rs` (`HandTimers`, line 77): the same struct and helpers once more under another name. About 30 lines.
- `crates/torchsnap-gadget-runtime/src/bridge_tests.rs` (`HandTimers`, line 5933): `jobs: Mutex<Vec<Box<dyn FnOnce() + Send>>>` without delays, `after` returns `TimerCancel::none()`, and `fire` runs the oldest armed job and says whether there was one. About 30 lines.
- `crates/torchsnap-gadget-runtime/src/timer_set_tests.rs` (line 11): the same queue plus one `AtomicBool` per armed job that the returned `TimerCancel` sets, with `fire_all` returning the delays, `cancelled` and `armed`. About 60 lines.

`FakeClock` (`crates/torchsnap-gadget-runtime/src/runtime/clock.rs`, `#[cfg(any(test, feature = "test-support"))]`) is what all five rigs pair the timers with, and `torchsnap-gadget-host` already takes it from there.

## Why it is worth less than it costs

Each copy is small, so the cost is not lines but drift: the three simple copies return `TimerCancel::none()`, so a lane or refresh-gate test cannot see that the code under test cancelled a timer, while the timer-set tests can. A test author picks whichever copy is near, and a bug that leaves a timer armed after cancel passes in the lane and refresh-gate tests.

## Proposal

Move the superset (`timer_set_tests.rs`'s version) next to `FakeClock` in `runtime/clock.rs` or a `runtime/test_timers.rs` under the same `cfg`, as `ManualTimers` with `fire_all`, `delays`, `armed` and `cancelled`. Delete the four smaller copies and import the shared one. The lane, session-request and refresh-gate tests then may add a check that a cancelled timer is cancelled where that matters, which is optional.

Alternative: leave the copies. They are test code, nobody outside sees them, and five is a small number.

What would break: nothing in product code. `fire_all` returns the delays in the superset and `()` in the copies, so callers that ignore the value need a `let _ =` or a second method.

## Effort and risk

Small. Five test files and one shared module; run the runtime's and gadget-host's tests.

## To assess

- Are five copies of 25 to 60 lines worth a shared item behind `test-support`, given that the feature's surface is checked by `lint-workspace-test-features`? The fake adds no seam to product code, so it does not widen what the feature can reach.
- Should the lane and refresh-gate tests start checking cancellation once they can?

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- The fifth copy (`HandTimers` in `bridge_tests.rs`, which fires the oldest job) is now in the Finding. The shared fake needs a one-at-a-time `fire` too, or that copy stays.
