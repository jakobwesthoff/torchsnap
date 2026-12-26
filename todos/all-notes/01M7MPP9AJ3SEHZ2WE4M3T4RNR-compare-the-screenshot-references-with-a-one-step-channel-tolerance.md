---
title: "Compare the screenshot references with a one-step channel tolerance"
kind: chore
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, testing, ci]
---
# Compare the screenshot references with a one-step channel tolerance

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S4-2 at `629b4af7`). The pixel-exact references were meant to depend only on embedded fonts (Inter, Geist Mono, ADR 0014) and GPUI's rasteriser, but the doc comment of `Tolerance` in `crates/torchsnap-ui/src/test_support/screenshot.rs` says glyph antialiasing differs between macOS versions and GPUs. A measurement on a second Mac confirmed a small difference, and Jakob decided the rule. It is not built yet: every comparison still passes `Tolerance::EXACT` (read 2026-12-26).

## Measured and decided

Run on a second Mac on 2026-11-17 (Apple M1, macOS 27.0 26A428, Xcode 27.0, at `663c8ff6`; the reference machine is an M4 Pro on macOS 27.0.1). The torchsnap-ui suite matched all 214 references exactly. The torchsnap-app suite matched 24 of 25; `welcome-welcome-light` differed in 2 of 1 331 200 pixels by one channel step each (248 against 247, x 352 and 927, y 719), antialiasing. 

The rule is for the macOS references. The Linux ones are drawn with lavapipe, whose pixels are the same on every machine (ADR 73), and stay exact. It does not make the macOS references hold on GitHub's runner, where macOS 26.7.3 draws glyph edges up to 110 steps differently (trial run, 2026-12-22).

Jakob decided on 2026-11-17 (asqr 01M7NMTG72R6BRHDB2FFERJPEF): every macOS reference compares with a channel tolerance of 1 and a pixel fraction of 0, so a pixel counts as equal when no channel differs by more than one step.

## Scope

- `Tolerance` (`crates/torchsnap-ui/src/test_support/screenshot.rs`) has `channel` and `pixel_fraction` and only the constant `EXACT`. Add the decided rule (`channel: 1`, `pixel_fraction: 0.0`) as the tolerance of the platform the tests run on: this one on macOS, `EXACT` on Linux. The same call sites compare both sets, so the choice belongs in one place in `screenshot.rs`. Use it in every reference comparison: `crates/torchsnap-ui/tests/visual/main.rs`, `check_both` in `crates/torchsnap-app/src/test_support/screenshots.rs`, and the scenes that pass a tolerance themselves (`windows/console/screenshots.rs`, `windows/launcher/screenshots.rs`).
- Keep `EXACT` where a test checks the comparison itself: `the_tolerance_admits_a_changed_pixel` and its neighbours in `windows/launcher/screenshots.rs`, and the tests in `screenshot.rs` (`a_channel_tolerance_forgives_small_steps_only` already pins the channel rule).
- Record the measurement and the rule in `docs/development.md`, next to the paragraph on `just test-visual` that today says the comparison is pixel-exact unless a call gives a `Tolerance`.

## Done when

`just test-visual` passes with the new rule on the reference machine, and a test shows that a one-step difference in one channel passes while a two-step one fails under it.

## Relations

- Relates to: [Run the control tests in a CI job](01M7MPMVC996MQC4XAK63K65WZ-run-the-control-tests-in-a-ci-job.md), the gate these tests belong in
