---
title: "Let a click beside the launcher card reach the app below"
kind: improvement
component: ui
horizon: someday
origin: request
tags: [gpui-rewrite, ux]
---
# Let a click beside the launcher card reach the app below

A click beside the launcher card dismisses the launcher but does not reach the window below it, so the user needs a second click to hit what they aimed at (confirmed on screen by Jakob, 2026-12-08). A plan for macOS exists; Jakob decided on 2026-12-08 (asqr round 271) to keep it out of 0.17: it is more work and more risk (a fast move and click) than he wants before the release. The full plan with a code sketch is attached to this todo (`click-through-plan.md`); the parts needed to start are below.

## Why the click is swallowed

The launcher window is transparent and larger than the card: mascot headroom, room for the tallest card, the shadow pad (`crates/torchsnap-app/src/windows/launcher/mod.rs`, `window_height`). WindowServer hit-tests the whole window frame, whatever the alpha. Measured on 2026-11-16 (release build of 43ba1cc8): with `setOpaque(false)` and `NSColor::clearColor()` in `prepare_panel` a probe window below got 0 clicks. GPUI never sets `ignoresMouseEvents`; its `hitTest:` override only routes presses between views of one window. The root's `on_mouse_down` handler dismisses on the clear area.

## Plan

- **Mechanism (macOS).** Switch the launcher window's `ignoresMouseEvents` on while the pointer is outside the card and the mascot (plus a margin of about 12 pt), off when it comes back. A local and a global `NSEvent` monitor for mouse moves follow the pointer; Apple asks for a permission only for key-event monitors. A timer is the fallback if the global monitor misses moves (Dock, menu bar, a full-screen Space). The pressed app below takes key status, and the launcher's existing activation observer dismisses it (`mod.rs`, the observer around line 495).
- **Contract.** `ContentRect` in `torchsnap-platform/src/geometry.rs` (window content coordinates, y down) and a defaulted method on `NativeWindow`: `fn set_pointer_regions(&self, window: RawWindowHandle, regions: &[ContentRect]) -> PlatformResult<()>`, default `Ok(())`. Linux, Windows and `Unsupported` keep today's behaviour. The app names only these two; nothing in it knows about `ignoresMouseEvents` or monitors.
- **Modules.** Platform: `pointer_regions.rs` (the shared decision: margin, contains, y flip; tested on every platform), `macos/pointer_regions.rs` (tracker, monitors, switching), `macos/window.rs` delegates, `fake/window.rs` records. App: `windows/launcher/pointer_regions.rs` builds the regions from the card bounds (the existing `card_bounds_recorder`) and the mascot and sends them only on change, through a `shell/present.rs` wrapper like `place_panel`.
- **Other platforms later.** Windows: switch `WS_EX_TRANSPARENT` from the pointer position, like macOS. X11: an XShape input shape from the same rectangles.
- **Wayland.** GPUI 0.3.0 already has `Window::set_input_region(Option<&[Bounds<Pixels>]>)` (`gpui` `window.rs`); `gpui_platform_linux` implements it for Wayland with `wl_surface.set_input_region`, and it is a no-op on X11. The compositor then sends presses outside the rectangles to the window below, so Wayland needs no pointer tracking: the app sets the card and mascot rectangles whenever they change. The app below takes the focus, and the launcher closes on focus loss as it does today. With the Linux port's overlay split (ADR 0083, `OverlayWindow`), the method belongs on the overlay trait rather than `NativeWindow`; the Wayland overlay can call GPUI directly from the app's translation, since the region is window state GPUI owns.

## Decisions (Jakob, 2026-12-08, asqr round 271)

- The mascot counts by the box of its visible pixels, not the whole image box.
- Scrolling and hover over the clear area reach the app below. Accepted.
- Every press on the clear area closes the launcher, right and middle presses too, the way macOS handles clicks outside a panel. If a right press does not take key status, add a global mouse-down monitor (about 30 lines).

## Size and order

About 330 to 360 production lines (120 to 150 of them in `macos/pointer_regions.rs`) and 360 to 430 test lines, plus an ADR amending ADR 0011 and a CHANGELOG line under Changed. Order: a throwaway spike on the Mac first (about 40 lines, a hard-coded card rect in `prepare_panel`) to check monitor coverage, the margin and the closing; then the rectangle and the shared decision; the trait method, fake, macOS tracker and `tests/panel.rs` checks; the mascot's visible box; the launcher wiring with tests, ADR and CHANGELOG.

## Risks to check on screen

- The global monitor misses moves over some targets, so a press on the card after crossing back goes through. Fallback: the timer.
- A fast move onto the card and an immediate press lands on the app below and closes the launcher. Worse than today's extra click; tune the margin, also while a heavy gadget view renders.
- A future control drawn beyond the card would let presses through.
- VoiceOver mouse-follow over the clear area now finds the app below.

The plan lists 17 screen checks (S1 to S17), among them: first press reaches the window below and closes the launcher; keys still work while the pointer rests on the clear area; text selection drags; mascot double press; the host confirmation and view overlays; two displays with different scales; the footer's overflow list; no CPU use from the monitors after the launcher hides; Spaces and Mission Control.

## Revisit when

0.17.0 has shipped, or Jakob finds the second click annoying in daily use.
