---
title: "Let a click beside the launcher card reach the app below"
kind: improvement
component: ui
horizon: someday
origin: request
tags: [gpui-rewrite, ux]
---
# Let a click beside the launcher card reach the app below

A click beside the launcher card dismisses the launcher but does not reach the window below it, so the user needs a second click to hit what they aimed at. Jakob decided on 2026-11-17 (asqr 01M7MNTJ7JJGAFGSMY1KR35S8R) to keep this for later.

## What was tried

Measured on 2026-11-16 with a release build of e1efbe3a on a throw-away profile (raw data, probe and scripts: logbook `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/benchmarks/timing-2026-11-16/`). With `setOpaque(false)` and `NSColor::clearColor()` set in `prepare_panel` the card draws identically, but a click beside the card and one far below it still do not reach a window below: a probe window under the launcher got 0 clicks (the same harness delivers the click to it when the launcher is hidden), and the launcher dismissed itself through its own mouse-down handler on the transparent area. WindowServer hit-tests the whole window, so a transparent background is not enough.

## Options

- Size the window to the card, its shadow and the mascot only. Clean, but it changes how card and mascot are placed.
- Toggle `ignoresMouseEvents` from a mouse-location check against the card's bounds.

## Revisit when

Jakob finds the second click annoying in daily use.

## Background

The investigation this todo grew out of (why the launcher opened and closed slower than the Tauri build) is closed: hiding lost AppKit's 170 ms window fade (animation behaviour None, `tests/panel.rs`), and Jakob decided on 2026-11-17 that the show path (median 47 ms from request to window on screen, 12 ms of it window creation) stays as it is rather than keeping the window alive between shows at the cost of idle memory.
