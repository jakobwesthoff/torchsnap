---
title: "Make the unfilled track and the thumb of a slider visible in the light theme"
kind: bug
component: ui
horizon: next
origin: review
tags: [rendering, gpui-rewrite, accessibility, ux]
---
# Make the unfilled track and the thumb of a slider visible in the light theme

In the light theme the unfilled part of the slider track is almost the same colour as the page background and barely visible, and the white thumb has only a faint shadow. At minimum (`slider-at-minimum-light`) the whole slider reads as a lone circle. The same holds for `slider-default-light`, `slider-unit-light` and the disabled states. The dark track is also very dark but still shows. Severity: fault, confidence likely. Not compared on Linux.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01, contrast not measured)

`crates/torchsnap-ui/src/controls/slider.rs` (`Slider::render`): the thumb is `palette.on_accent` with a 1 px `palette.border` and `shadow_sm()`, and the track is `palette.surface_subtle` with the accent fill drawn over the filled part. In the light theme `surface_subtle` is close to `surface`. `crates/torchsnap-ui/src/theme/colors_tests.rs` holds the contrast pairs the palette must reach; whether a pair for the slider track against the surface exists was not checked.

## Proposal

The lead's recommendation: the track one step darker and the thumb with a clearer edge, held to the 3:1 rule for the visible parts of a control (WCAG non-text contrast), with a test on the ratio of the track against the surface and of the thumb against the track. Check the disabled look keeps its dimming against the stronger track, and check the other controls that use `surface_subtle` as a trough (switch, progress bar) for the same weakness.

## Evidence

- [R21, the slider at its minimum](_assets/01M8RP3ETZFYYJYP1RM0CVNYJN-make-the-unfilled-track-and-the-thumb-of-a-slider-visible-in-the-light/R21.png) and [the whole picture](_assets/01M8RP3ETZFYYJYP1RM0CVNYJN-make-the-unfilled-track-and-the-thumb-of-a-slider-visible-in-the-light/R21-full.png) (`slider-at-minimum-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen); no note.
