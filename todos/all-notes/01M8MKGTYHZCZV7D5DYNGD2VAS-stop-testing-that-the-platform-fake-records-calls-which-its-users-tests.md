---
title: "Stop testing that the platform fake records calls, which its users' tests already rely on"
kind: refactor
component: platform
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, simplification]
---
# Stop testing that the platform fake records calls, which its users' tests already rely on

`torchsnap-platform`'s `fake` module, the stand-in for the operating system in the app's and the updater's tests, carries about 870 lines of tests of its own. Most check that the fake records a call, returns the error a test chose, or hands back what a test set. The app's tests read the same records in 332 places, so a fake that stopped recording would fail them at once. Keeping only the tests of the fake's few rules that copy the real platform's behaviour would halve the module's tests without losing a check.

## Finding

`crates/torchsnap-platform/src/fake/` (the fakes 1737 lines in all, behind `#[cfg(test)]` or the crate's `test-support`):

- `tests.rs` (487 lines): `calls_are_recorded_in_order_with_their_arguments`, `a_failing_operation_is_recorded_and_returns_its_error`, `the_new_window_calls_are_recorded_and_the_cursor_display_follows_the_cursor`, `unhiding_is_recorded_and_the_active_state_follows_the_test`, `the_activation_policy_switches_are_recorded`, `prepare_panel_set_frame_and_show_are_recorded_with_the_frame`, `every_fallible_window_call_fails_when_set_to_fail_and_is_still_recorded`, `tray_keeps_the_menu_and_relabels_and_hides_items`, `the_clipboard_offers_the_types_a_test_set`, `a_script_answers_with_the_output_a_test_set_and_fails_without_one`, `the_unsupported_services_refuse_the_new_calls`, and the hotkey tests from line 205.
- `bundle_tests.rs` (226 lines): `records_each_call_with_its_paths`, `returns_the_error_a_test_chose_and_still_records_the_call`, `a_failing_operation_builds_a_new_error_for_each_call`, `the_generic_failure_switch_applies_too`, and the volume probes (`a_bundle_below_a_read_only_mount_is_on_a_read_only_volume`, `a_mount_point_is_matched_by_whole_path_components`).
- `alerts_tests.rs`, `appearance_tests.rs`, `system_tests.rs`, `resources_tests.rs` (156 lines together): record, fail, refuse.

The users: `rg '\.calls\(\)'` finds 332 reads of the record in `crates/torchsnap-app/src/**/*tests*.rs`; `adapters/bundle_swap_tests.rs` asserts the `BundleInstaller::*` calls, and `crates/torchsnap-updates/src/location_tests.rs` uses the read-only and disk-image volumes.

## Why it is worth less than it costs

A test of a recording fake checks the test infrastructure, not the product. When the fake breaks, the tests that use it fail with the product test's name, which says more than the fake's own test does. The fake's tests serve one real case: a rule in the fake that mirrors a rule of the real platform, so a test author can trust it. The hotkey pause and resume semantics (`a_replace_while_paused_is_live_and_judged_only_after_the_resume`, `a_resume_reports_a_key_that_was_refused_and_works_now`) and the whole-path-component mount match are such rules. "Records the call" and "returns the chosen error" are not.

`CLAUDE.md` asks for thorough coverage of every piece of code touched, which is why these exist. This finding asks whether test doubles count as code that needs tests of its own when their users' tests exercise every path.

## Proposal

Delete the tests that only check recording, chosen errors, chosen answers and refusals of unsupported services (roughly 29 of the 41). Keep the tests of the rules the fake copies from the platform: the hotkey pause, replace and resume tests, the volume probe tests, the tray relabel and hide test if the app relies on its semantics.

Then write the rule down in `docs/development.md` ("Tests"): a fake gets tests for rules it copies from the real thing, not for recording.

What would be lost: a failure inside the fake would show first as a failure of a product test. That is a worse message for the fake's author and the same for everyone else.

## Effort and risk

Small. Delete tests in six files (41 tests there today); run the platform, app and updater tests to see nothing else depended on them. No product code.

## To assess

- Does Jakob want the coverage rule of `CLAUDE.md` to apply to test doubles? If yes, this finding is dropped; if not, the same reasoning applies to the other fakes (`crates/torchsnap-app/src/test_support/`, `crates/torchsnap-control/src/host_testing_tests.rs`), whose self-tests are fewer.
- Which of the kept tests really mirror platform behaviour the app depends on? The tray test is the unclear one.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: decide (a rule question). Holds, with one fact wrong: `fake` is a plain `pub mod fake;` (`lib.rs:28`), always compiled, not behind `cfg(test)` or a feature.
- Question for Jakob: does the CLAUDE.md coverage rule apply to test doubles, or do fakes get tests only for rules they copy from the real platform? I lean to the second, written into `docs/development.md`.
- Separately, whether the fake should be behind the `test-support` feature (it is compiled into every build of the platform crate today) is worth a look in the same step.
