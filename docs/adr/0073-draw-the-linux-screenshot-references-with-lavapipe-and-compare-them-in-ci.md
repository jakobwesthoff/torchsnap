# 73. Draw the Linux screenshot references with lavapipe and compare them in CI

Date: 2026-12-22

## Status

Accepted

Amends [55. Run the screenshot tests with the other tests in nextest groups and leave them out of CI by a profile](0055-run-the-screenshot-tests-with-the-other-tests-in-nextest-groups-and-leave-them-out-of-ci-by-a-profile.md)

## Context

ADR 55 left the screenshot tests out of CI until it was known whether the references hold on GitHub's runners. A trial run on 2026-12-22 compared 434 pictures on `ubuntu-latest` and on `macos-latest` (macOS 26.7.3).

- On Linux every picture differed from its reference by at most 3 of 255 steps in a colour channel. The runner has no GPU and draws with lavapipe, Mesa's software Vulkan driver. Drawn with lavapipe on a developer's machine, the pictures were identical to the runner's in every pixel, with Mesa 26.2.8 there and 26.2.4 on the runner.
- On macOS 408 of the 434 pictures differed. Apart from the page of the Developer settings, whose macOS references were out of date, the differences are single pixels at the edges of glyphs, by up to 110 steps. The references came from a Mac with macOS 27.

## Decision

On Linux the screenshot tests always draw with lavapipe. `tools/nextest`, through which `just test` and `just test-visual` run the tests, sets `VK_LOADER_DRIVERS_SELECT` to lavapipe and `LIBGL_ALWAYS_SOFTWARE` to 1 unless they are set. The references under `tests/references/linux/` are drawn that way, and the comparison stays exact.

The CI job `visual` runs `just test-visual` on `ubuntu-latest` and uploads the pictures that do not match when it fails.

The Linux job is the general layout check. The detailed comparison with the macOS references runs locally on a Mac. The CI job on macOS keeps the profile `without-screenshots`.

## Consequences

- A change that alters a picture turns CI red until its Linux references are updated.
- The tests need lavapipe installed on a Linux machine, also one with a GPU.
- A test started with plain `cargo test` draws with the machine's GPU and can differ from its reference by a few steps. `just test-unit` sets the two variables itself, as it runs without `tools/nextest`.
