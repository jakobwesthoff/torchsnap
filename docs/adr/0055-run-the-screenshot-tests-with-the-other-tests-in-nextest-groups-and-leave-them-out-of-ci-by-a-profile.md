# 55. Run the screenshot tests with the other tests in nextest groups and leave them out of CI by a profile

Date: 2026-12-03

## Status

Accepted

Amends [51. Run the workspace tests under cargo-nextest and keep the workspace without a workspace-hack crate](0051-run-the-workspace-tests-under-cargo-nextest-and-keep-the-workspace-without-a-workspace-hack-crate.md)

Amended by [65. Find the resources of a Linux install in share/torchsnap next to bin, ship the emoji font there and branch for macOS and Linux only](0065-find-the-resources-of-a-linux-install-in-share-torchsnap-next-to-bin-ship-the-emoji-font-there-and-branch-for-macos-and-linux-only.md): the screenshot tests on Linux register the emoji font from the checkout.

Amended by [73. Draw the Linux screenshot references with lavapipe and compare them in CI](0073-draw-the-linux-screenshot-references-with-lavapipe-and-compare-them-in-ci.md): CI compares the Linux pictures, drawn with lavapipe, and only its macOS job leaves the screenshot tests out.

## Context

The screenshot tests of `torchsnap-ui` and `torchsnap-app` sat behind a `visual-tests` cargo feature of each crate. The feature turned on nothing the tests did not already have. It kept the tests out of `just fullcycle`, and a full check built the test executable of both crates a second time and ran `check` and `clippy` a third time with the feature. On 2026-11-29 a theme change altered 19 window references and no gate noticed.

A story run peaks at about 2.9 GB, so running as many of these tests as there are cores can exhaust the memory of a small machine. Whether the references hold on GitHub's macOS runner is open (todos `01M7MPMVC996MQC4XAK63K65WZ` and `01M7MPP9AJ3SEHZ2WE4M3T4RNR`).

## Decision

Both `visual-tests` features and the `required-features` of the `visual` test target are gone. The screenshot modules are plain `#[cfg(test)]` modules, so `just test` runs them with all other tests from one test executable per crate.

`.config/nextest.toml` puts them in the test group `screenshots` with `max-threads = 2`, selected by `binary(visual) | test(screenshots) | test(under_a_parent)`. Its profile `without-screenshots` leaves them out. `.github/workflows/ci.yml` selects it through `NEXTEST_PROFILE` until the runner question is settled, then the variable goes.

`just test-visual` runs only the screenshot tests. `just test-visual-update` records the references, without the tests that plant a changed pixel.

## Consequences

- One build of each crate's test executable, and `lint-workspace-clippy` needs no feature flags.
- On Linux the screenshot harness registers the emoji font from the checkout (`assets/fonts/TorchsnapEmoji.ttf`, ADR 65) and panics when the checkout lacks it.
- A machine can hold two renderers at once. A run of all tests is bounded by the longest test, `every_story_matches_its_references`, at about 18 s.
- The CI run on macOS does not run the screenshot tests until the profile is dropped.
