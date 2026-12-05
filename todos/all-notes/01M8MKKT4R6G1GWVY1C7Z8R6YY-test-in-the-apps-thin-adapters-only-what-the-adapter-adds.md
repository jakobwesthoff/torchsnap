---
title: "Test in the app's thin adapters only what the adapter adds"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing]
---
# Test in the app's thin adapters only what the adapter adds

Several adapters in `crates/torchsnap-app/src/adapters/` hand each port method to one call of a host crate. Their test files run that crate's behaviour again through the adapter: the update machine's phases, the installer's undo. The crate below already tests the same behaviour in more depth, in two cases under the same test name. An adapter's tests should cover what the adapter itself does, which is a mapping, an error text or a stream.

## Finding

- `adapters/update.rs` (172 lines): `impl UpdatePort for CoreUpdate` is seven methods of one line each (`self.machine.run_check(trigger)`, `self.machine.skip(version)`, ...). Its own logic is `lag_to_phase` (a lagged receiver gets the current phase) and `UnavailableBackend` (a setup error answers every call).
- `adapters/update_tests.rs` (283 lines, 11 tests). Three test that own logic: `a_lag_becomes_the_current_phase`, `an_unavailable_backend_keeps_the_setup_error_as_the_cause_of_each_failure`, `a_subscription_sees_an_event_sent_before_its_first_poll`. The other eight drive the machine through a fake backend: `a_failed_check_ends_in_failed`, `a_check_without_a_release_ends_up_to_date`, `a_manual_check_that_finds_a_release_announces_checking_then_available`, `a_manual_check_while_an_offer_waits_shows_the_window_and_asks_the_feed_nothing`, `closing_the_window_keeps_an_offer_that_waits`, `install_reports_progress_writes_the_marker_and_relaunches`, `a_failed_install_ends_in_failed_without_a_marker`, `skip_stores_the_version_and_returns_to_idle`.
- `crates/torchsnap-updates/src/state_tests.rs` (1928 lines, 83 tests) has each of them against the machine itself: `skip_stores_the_version_and_returns_to_idle` (line 1803, the same name and nearly the same body), `a_manual_check_while_an_update_waits_only_shows_the_window`, `a_manual_check_without_news_walks_checking_then_up_to_date`, `manual_failure_is_shown_and_remembered`, and a dozen on failed installs and markers.
- `adapters/install.rs` (179 lines) is the same shape over `torchsnap-install`: `uninstall`, `undo`, `confirm`, `dismiss` each call the installer or the queue and wrap the error in a `PortError`. `adapters/install_tests.rs` (400 lines, 17 tests) walks uninstall then undo, confirm installs and leaves a pending change, dismiss drops a request, the reopen marker is taken once. `torchsnap-install` has 282 tests, among them seven `undo_of_...` cases and `the_reopen_marker_is_taken_once` under the same name.
- Not this pattern: `adapters/launcher.rs` (597 lines of real mapping, icon reading and limits; its 2018 lines of tests test that), `adapters/settings.rs` (the write lock and the announce order are the adapter's own), `adapters/console.rs`.

## Why it is worth less than it costs

The case a pass-through test serves is a method wired to the wrong call. One call per method shows that. Repeating the machine's scenarios through the port adds a second place to update when the machine's behaviour changes, and a failure there says nothing the lower test did not say first. The app's test executable is the largest and slowest to link, so tests are cheapest kept out of it.

## Proposal

In `update_tests.rs` keep the three tests of the adapter's own logic and one wiring test that calls each port method once and sees the machine react. In `install_tests.rs` keep what the adapter adds: the `PortError` texts and details (`a_refused_uninstall_carries_the_reason_as_detail`, `confirming_an_unknown_request_fails_with_the_reason_as_detail`), the merged change stream, the path to id mapping, the relaunch callback. Drop the scenarios the crates below own. Check each dropped test against its twin before deleting.

What would be lost: a second run of about fifteen scenarios with the real store behind the port. If one of them covers a seam the lower test fakes (for example the real settings store in the update adapter's rig), keep that one and say so in its comment.

## Effort and risk

Small. Test code only, about 400 lines. The risk is deleting a test whose twin is weaker than it looks; compare bodies, not names.

## To assess

- Does Jakob want an adapter-level scenario per feature as an integration check? Then one per adapter, not the list.
- The same question applies to `adapters/gadgets_tests.rs` (543 lines over a 257-line adapter) and `adapters/host_services_tests.rs`; I did not compare those against `torchsnap-gadget-host`.

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds; one twin differs in body (`closing_the_window_keeps_an_offer_that_waits` against `..._and_settles_a_result`), so compare bodies, as the todo warns. The install tests: 18, not 17. The install crate has uncommitted edits now; start after they land.
