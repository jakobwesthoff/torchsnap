---
title: "Trim the tests that check the visual suite itself down to the ones the references do not cover"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing]
---
# Trim the tests that check the visual suite itself down to the ones the references do not cover

Of the 28 tests in the `visual` target of `torchsnap-ui`, two compare pictures. The other 26 check the suite: that story names are unique (four ways), that every story draws something (four ways), that a changed pixel fails (also proven in two more places), that no reference is stale (twice in one run). Most of them repeat what `every_story_matches_its_references` already asserts or what a reference picture shows.

## Finding

`crates/torchsnap-ui/tests/visual/`:

- Unique names, four times: `check_stories` (`harness.rs` line 181) asserts `duplicate_stem(stories) == None` on every run. Beside it `stories::tests::the_registry_has_no_duplicate_stories` uses a second function `first_duplicate` (`stories/mod.rs`) for the weaker check on group and name, `stories::markdown::tests::story_names_are_unique` runs that on one module's slice, and `a_repeated_group_and_name_is_found` plus `harness::tests::stories_that_collapse_to_one_stem_are_found` test the two functions.
- "Is drawn", four times: `stories::tests::every_registered_story_is_drawn_with_a_height` opens every story once more to assert a height above zero; `stories::shortcut_recorder::tests::every_recorder_story_is_drawn`, `stories::select::tests::every_story_is_drawn_and_the_open_ones_show_their_list` and `stories::modal::tests::every_modal_story_draws_its_card_inside_the_story` do it per module. An empty story shows as an empty reference PNG, which the author looks at before committing (`docs/development.md`, "look at the changed PNGs").
- Lists that mirror the registry: `stories::tests::the_registry_lists_every_component_group` names 23 groups by hand; `stories::shortcut_recorder::tests::the_selectors_name_the_stories` compares the module's five stories with a literal list of the same five. A story that disappears already fails the run as "reference without a story".
- Stale references, twice per run: `check_stories` pushes a failure for each stale reference, and `no_reference_is_left_without_a_story` (`main.rs` line 71) asserts the same list is empty.
- "A changed pixel fails", three places: `test_support::screenshot::tests::a_changed_colour_fails_and_leaves_a_difference_image` and `a_tolerated_change_passes` on 4 by 4 images (`crates/torchsnap-ui/src/test_support/screenshot_tests.rs`); `a_planted_colour_change_fails` in `main.rs`, which renders the theme palette story to plant one pixel; and in the app `windows::launcher::screenshots::a_changed_rendering_fails_against_its_reference` and `the_tolerance_admits_a_changed_pixel`, which render the whole launcher twice more. `just test-visual-update` has to `--skip` the app's two so they do not store the planted pixel.
- `Tolerance::pixel_fraction` is set to something other than zero only by those tolerance tests. Every real comparison passes `Tolerance::EXACT`, and the decided rule of todo `01M7MPP9AJ3SEHZ2WE4M3T4RNR` is a channel step of 1 with a fraction of 0.

## Why it is worth less than it costs

These tests guard the test suite against its author. The mistakes they catch (two stories with one name, a story that draws nothing, a group left out of the registry) all surface in the one test that matters, as a duplicate stem, an empty picture or a stale reference. The cost is small per test, but it is 20 tests, two duplicate-finders, three hand-kept lists and extra renderings of every story and of the launcher in each visual run.

## Proposal

Keep: `every_story_matches_its_references`, the comparer's unit tests in `screenshot_tests.rs`, the two alignment tests, and the harness tests that pin behaviour a story author relies on (window size and padding, the focus ring of a tab stop, the appearance installed).

Remove: `first_duplicate` and its three tests; the four "is drawn" tests (keep the two assertions that say more than "drawn": the open select shows its list, the recording recorder is taller, if they are not already unit tests of the components); the two mirrored lists; `no_reference_is_left_without_a_story`; `a_planted_colour_change_fails` and the app's two planted tests, with the `--skip` flags in `test-visual-update`.

Drop `pixel_fraction` from `Tolerance` when the one-step channel rule lands, with `a_tolerated_change_passes`.

What would be lost: an end-to-end proof per crate that a planted pixel fails with the real references directory. The comparer's unit tests prove the comparison; that the suite calls the comparer is visible in `check_stories` and `check_both`.

## Effort and risk

Small. Only test code. The stale-reference tests in `harness_tests.rs` now cover `delete_stale_references` and `stale_references`; keep them when trimming.

## To assess

- Has any of the meta tests caught a real mistake during the rewrite? The logbook's failure lists would show it.
- Is the planted-pixel test per crate wanted as a canary for the harness (for example a renderer that silently returns blank images)? One canary in `torchsnap-ui` would do for both crates.

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. The target has 30 tests, not 28; the rest holds.
- Keep one planted-pixel canary in `torchsnap-ui` for both crates. Do after the running fix of 01M8MJMFJN (same `check_stories`).

## Relations

- Relates to: [Drop the visual test that renders every story twice](01M8MJD9KGPAWGRG58ZWX49AKK-drop-the-visual-test-that-renders-every-story-twice.md)
- Relates to: [Run the screenshot tests in the normal test run and drop the visual-tests features](01M8MJPHWKRPN3A5939GCAVZV6-run-the-screenshot-tests-in-the-normal-test-run-and-drop-the-visual.md)

Found by Fable in the review of 2026-11-29 (tests).
