---
title: "Measure why the launcher opens and closes slower than the Tauri build"
kind: investigation
component: ui
origin: request
tags: [gpui-rewrite, performance]
---
# Measure why the launcher opens and closes slower than the Tauri build

Jakob noticed on 2026-11-16 that the GPUI launcher seems to appear and disappear more slowly than the Tauri build. No measurement exists yet. Two suspected causes, read in the code:

1. The launcher window is created on every show and closed on every hide (ADR 0074, chosen for memory: QA3 measured about 35 MB idle after a dismiss against 164 MB for Tauri). Each show builds an `NSWindow` with a Metal layer and draws a first frame; Tauri ordered a kept, hidden window in and out.
2. No `animationBehavior` is set on the launcher panel (`prepare_panel` in `crates/torchsnap-platform/src/macos/window.rs`), so AppKit may play its default open and close animation.

A third item belongs to the same test: GPUI gives transparent windows a background of alpha 0.0001 (Zed commit `1d684c8890`, for the shadow of translucent Zed windows), so the launcher window takes clicks over its whole area. Setting a real `clearColor` in `prepare_panel` might let a click beside the card reach the app below (asked in asqr on 2026-11-16).

## What to do

Measure in an isolated instance (`TORCHSNAP_PROFILE_DIR`, the control channel's `show`/`hide` and timestamps of the first drawn frame and of the window leaving the screen), against Tauri 0.16 for comparison. Then try `NSWindowAnimationBehaviorNone` and measure again. Only if creation itself is slow, discuss keeping the window between shows, which trades against the memory result of ADR 0074. It opens launcher windows on screen, so run it when Jakob is not working at the machine.
