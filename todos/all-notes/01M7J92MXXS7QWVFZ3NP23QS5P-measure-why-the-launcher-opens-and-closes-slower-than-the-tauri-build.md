---
title: "Measure why the launcher opens and closes slower than the Tauri build"
kind: investigation
component: ui
status: needs-discussion
origin: request
tags: [gpui-rewrite, performance]
---
# Measure why the launcher opens and closes slower than the Tauri build

Jakob noticed on 2026-11-16 that the GPUI launcher seems to appear and disappear more slowly than the Tauri build. The hide half is answered and fixed. The show half is measured but its remaining cost is not acted on, and the click-through trial found nothing to adopt.

## Measured on 2026-11-16

Release build of e1efbe3a on a throw-away profile (`TORCHSNAP_PROFILE_DIR`, test instance), driven only through the control socket. 40 show and hide rounds per variant, 400 ms apart, after two warm-up rounds. A Swift probe polls `CGWindowListCopyWindowInfo` for the window of the instance as fast as it can and timestamps every change, from the moment it writes the `show` or `hide` request. A build with `eprintln` stamps in the app, on the same monotonic clock, split the show. Calibration: a plain AppKit window ordered in and out with animation behaviour None and observed the same way takes a median of 16.5 ms to be listed and 17.5 ms to be gone, which is the floor of the method. Raw data, probe, scripts and patches: logbook `benchmarks/timing-2026-11-16/`.

| | show request to window on screen (median, p90) | hide request to window gone (median, p90) |
|---|---|---|
| baseline | 37 ms, 54 ms (instrumented build 47, 54) | 181 ms, 192 ms |
| `NSWindowAnimationBehaviorNone` | 48 ms, 55 ms | 32 ms, 37 ms |
| and a real `clearColor` | 47 ms, 58 ms | 33 ms, 41 ms |

- Hide: the default AppKit window animation is a fade of the closed window over about 170 ms (the alpha steps are in the trace). Animation behaviour None removes it; this is committed (platform test `tests/panel.rs`, CHANGELOG). The 32 ms left is close to the 17.5 ms floor.
- Show: the window appears at once, with no animation. In the app, the window exists after a median of 12 ms (creation with the first render), `makeKeyAndOrderFront` returns after 21 ms, and the compositor lists the window about 25 ms later (floor 16.5 ms). Passing `display: false` to `setFrame` changed nothing. Keeping a hidden window between shows would save at most the 12 ms of creation, and the rest stays.
- The Tauri reference of about 11 ms was measured at a different point (not the window being listed) and Tauri was not run again: it cannot be isolated from Jakob's profile and running app. The two numbers are not comparable.
- clearColor: with `setOpaque(false)` and `NSColor::clearColor()` set in `prepare_panel` the card draws identically (screenshots of the card over a teal window compared by eye: shadow and card unchanged), but a click beside the card and one far below it still do not reach a window below. A probe window under the launcher got 0 clicks (the same harness delivers the click to it when the launcher is hidden) and the launcher dismissed itself through its own mouse-down handler on the transparent area, as before. WindowServer keeps hit-testing the whole window, so nothing was adopted.

## Left for a decision

- Keep the window between shows to save about 12 ms of a roughly 47 ms show. It trades against the memory result of ADR 0074 (about 35 MB idle against 164 MB for Tauri). Not implemented.
- Letting a click beside the card reach the app below needs another mechanism (a window that is only as large as card and shadow, or `ignoresMouseEvents` toggled by a mouse-location check); not tried.
