---
title: "Compare the screenshot references with a one-step channel tolerance"
kind: chore
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, testing, ci]
---
# Compare the screenshot references with a one-step channel tolerance

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S4-2 at `542da996`). The pixel-exact references are meant to depend only on embedded fonts (Inter, Geist Mono, ADR 0105) and GPUI's rasteriser. That the references then hold on another Mac, another macOS version or CI's `macos-latest` has not been run. `test_support/screenshot.rs` (around lines 25-28) says antialiasing differs between macOS versions and GPUs.

## Problem

The screenshot tests of torchsnap-ui and torchsnap-app run from `just test-visual` only, behind the `visual-tests` features, and compare with `Tolerance::EXACT`. Whether a second machine passes them is unknown (2026-11-17). A failure there invites `TORCHSNAP_UPDATE_REFERENCES=1` or a wider tolerance, which also hides real regressions in the same PNGs.

## Measured and decided

Run on a second Mac on 2026-11-17 (Apple M1, macOS 27.0 26A428, Xcode 27.0, at d85d3414; the reference machine is an M4 Pro on macOS 27.0.1). The torchsnap-ui suite matched all 214 references exactly. The torchsnap-app suite matched 24 of 25; `welcome-welcome-light` differed in 2 of 1 331 200 pixels by one channel step each (248 against 247, x 352 and 927, y 719), antialiasing. Raw result in the rewrite logbook, `plans/second-mac-result-2026-11-17/`.

Jakob decided on 2026-11-17 (asqr 01M7NMTG72R6BRHDB2FFERJPEF): every reference compares with a channel tolerance of 1 and a pixel fraction of 0, so a pixel counts as equal when no channel differs by more than one step. Record the measurement and the rule in `docs/development.md`.

## Suggested fix

Run `just test-visual` on a second Mac. When it passes, record that in `docs/development.md`. When it fails, decide the cross-machine tolerance with the measured differences, not a guess.

## Test

`just test-visual` passes on a second machine.

## Relations

- Relates to: [Run the control and visual tests in a CI job](01M7MPMVC996MQC4XAK63K65WZ-run-the-control-and-visual-tests-in-a-ci-job.md), the gate these tests belong in
