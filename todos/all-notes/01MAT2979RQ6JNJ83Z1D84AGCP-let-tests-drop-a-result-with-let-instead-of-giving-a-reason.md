---
title: "Let tests drop a result with `let _ =` instead of giving a reason"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [cleanup, testing, error-handling]
---
# Let tests drop a result with `let _ =` instead of giving a reason

From the cleanup review of 2026-12-26, found by one reviewer and counted by script. More than half of the calls of `best_effort::discard` are in test code, where the reason they demand says nothing.

## Changes a rule

`docs/development.md`, "Lints", and ADR 0041 (Errors: thiserror at crate boundaries, anyhow with context inside), last bullet of the decision.

- **What they say.** The guide: "`let_underscore_must_use`, `map_err_ignore` and `unused_result_ok` are denied in every crate under `crates/`, tests included. A result that nobody needs goes through `torchsnap_base::best_effort::discard`, with the reason." The ADR: "An intended site carries `#[expect(..., reason = "...")]`."
- **What they wanted.** No failure is dropped by accident.
- **What it costs today.** About 160 calls in tests over about 550 lines, more than in product code. Some 80 drop the result of a `send`, for "the test may be gone" or "the test may have stopped waiting".
- **Why change it.** In product code the reason records a decision. In a test's own channel there is none to record. The ADR and the guide also name two different ways for product code, and the code uses the guide's.
- **What would be lost.** A test that drops the error of its own setup step is no longer stopped by the lint. `let _ =` stays visible in a review.
- **The new text of the guide**, in place of the two sentences:

      `let_underscore_must_use`, `map_err_ignore` and `unused_result_ok`
      are denied in every crate under `crates/`. In product code a result
      that nobody needs goes through
      `torchsnap_base::best_effort::discard`, with the reason. Tests may
      write `let _ = ...`; the other two lints hold there as well.

  The sentence on `.ok()` after it stays.
- **The amending ADR would say:** "In product code a result nobody needs goes through `best_effort::discard`, which takes the reason. Any other intended site carries `#[expect(..., reason = "...")]`. Tests may drop a result with `let _ =`."

## Work

`#![cfg_attr(test, allow(clippy::let_underscore_must_use))]` in the `lib.rs` or `main.rs` of each crate, and an inner `allow` in the root file of each integration test that needs it. Helpers behind a `test-support` feature are not `cfg(test)` and keep the rule. An `#[expect]` of this lint in a test file is then unfulfilled and goes; `swap_probe_tests.rs` and `macos/bundle_tests.rs` in `torchsnap-platform` have one.

Change the existing calls when a test file is touched anyway. They stay valid.

## To decide

1. The rule, and the calls on touch. I recommend it. It is a small commit and stops the growth.
2. The rule and all calls in one go. It saves about 400 lines at once and touches many test files.
3. Leave it.

Best argument against it: one rule for all code is easier to remember than one with an exception for tests.

Effort: small.
