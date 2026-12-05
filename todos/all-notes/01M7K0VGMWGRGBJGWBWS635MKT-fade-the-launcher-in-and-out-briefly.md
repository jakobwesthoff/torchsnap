---
title: "Fade the launcher in and out briefly"
kind: improvement
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Fade the launcher in and out briefly

The launcher's hide used AppKit's default window animation, a fade of about 170 ms (181 ms median until off screen), which Jakob felt as slow. 6eff3fcf set `NSWindowAnimationBehaviorNone` on the panel (hide 32 ms). Jakob then said (asqr 2026-11-16 21:27): "eine gewisse animation ist in ordnung. das soll nicht ruckartig gehen", and chose (21:29) a short own fade in both directions: about 80 ms when it opens and about 100 ms when it closes, ease-out, no fade when macOS "Reduce motion" is on. He asked how much work it is.

## Proposal

- Animate the window's alpha on the platform side (`NSAnimationContext` with a duration and ease-out timing, `animator().setAlphaValue`) in `crates/torchsnap-platform/src/macos/window.rs`, or the root element's opacity in GPUI; pick the one that does not delay the first frame or keyboard focus.
- Show: the window appears at alpha 0 and fades to 1 over ~80 ms; typing works from the first moment.
- Hide: fade to 0 over ~100 ms, then close the window (the launcher is created per show, ADR 0074); a show that arrives during the fade-out cancels it and reuses or replaces the window without a flash; a second hide during the fade is a no-op.
- Reduce motion (`Theme::reduce_motion`, synced at show): no fade.
- The durations live in named constants so Jakob can tune them after trying the bundle.

## Done when

Tests through the platform seam (fade requested with the durations, skipped under reduce motion, re-show during fade-out); measured on screen with the probe of the timing package (`~/playground/2026_11_15_torchsnap-gpui-launcher-experiment/benchmarks/timing-2026-11-16/`): alpha ramps over the set durations and the window is gone at the end of the hide.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
