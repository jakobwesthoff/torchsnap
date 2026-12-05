---
title: "Run the screenshot references on a second Mac and decide the tolerance"
kind: chore
component: ui
status: blocked
origin: review
tags: [gpui-rewrite, rewrite-review, testing, ci]
---
# Run the screenshot references on a second Mac and decide the tolerance

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S4-2 at `542da996`). The pixel-exact references are meant to depend only on embedded fonts (Inter, Geist Mono, ADR 0105) and GPUI's rasteriser. That the references then hold on another Mac, another macOS version or CI's `macos-latest` has not been run. `test_support/screenshot.rs` (around lines 25-28) says antialiasing differs between macOS versions and GPUs.

## Problem

The screenshot tests of torchsnap-ui and torchsnap-app run from `just test-visual` only, behind the `visual-tests` features, and compare with `Tolerance::EXACT`. Whether a second machine passes them is unknown (2026-11-17). A failure there invites `TORCHSNAP_UPDATE_REFERENCES=1` or a wider tolerance, which also hides real regressions in the same PNGs.

## Suggested fix

Run `just test-visual` on a second Mac. When it passes, record that in `docs/development.md`. When it fails, decide the cross-machine tolerance with the measured differences, not a guess.

## Test

`just test-visual` passes on a second machine.

## Relations

- Relates to: [Run the end-to-end control tests and visual tests in a required gate](01M7MPMVC996MQC4XAK63K65WZ-run-the-end-to-end-control-tests-and-visual-tests-in-a-required-gate.md), the gate these tests belong in
- Blocked by: access to a second Mac
