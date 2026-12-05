---
title: "yabai does not manage the GPUI windows as normal windows"
kind: bug
component: platform
horizon: next
origin: request
tags: [gpui-rewrite, macos]
---
# yabai does not manage the GPUI windows as normal windows

Jakob reported on 2026-11-16 (first test of the rewrite, release binary from `cargo run --package torchsnap-app --bin torchsnap --release` in torchsnap-rewrite, about 12:08 UTC) that the Settings window behaves like an overlay: "das settings window erscheint irgendwie als \"overlay\" fenster auf meinem system. das ist auf jeden fall irgendwie speziell obwohl es das eigentlich nicht sein sollte, denn es wird von meinem yabai tiling manager nicht als ein normales fenster erkannt. soll das so?" Later the same day he called it "the windows not identified as normal windows", so the other GPUI windows (welcome, update, developer tools) are probably affected too. It is not intended: these are ordinary app windows and should tile like any other. The lead noted it in the logbook journal and asked for yabai's window query, then dropped it; this todo is the record.

## Problem

Cause found on 2026-11-16 by the rw-yabai investigation (agent run, read-only yabai v7.1.25, own test instance on a throw-away profile, details in the logbook's `plans/rw-yabai-log.md` and below):

- yabai shows every window of the GPUI app (Settings, Welcome, the launcher panel) with `role: ""`, `subrole: ""`, `has-ax-reference: false`, `can-resize: false`, `can-move: false`, `is-visible: false`, although the windows are on screen.
- The Accessibility API itself reports them correctly: the app element has `AXWindows` with both windows, `AXFocusedWindow` and `AXMainWindow` set; each window is `AXWindow`/`AXStandardWindow` ("standard window") with close, zoom, minimize buttons and `AXGrowArea`. So the rewrite's a11y tree, the style mask and the window class are not the cause.
- Control with a plain AppKit app (no GPUI; an NSWindow titled, closable, resizable, miniaturizable): launched with the Accessory activation policy, yabai shows exactly the GPUI picture (no AX reference); launched Regular, it is a managed `AXStandardWindow`. Launched Regular and switched to Accessory after 2 s (the Tauri build's order), or Accessory then Regular then Accessory again (shortest toggle measured: Regular at 0.05 s, Accessory at 0.1 s, window at 5 s), the window has an AX reference and is managed. A same-tick toggle was not measured yet.
- Cause: yabai attaches its AX observer to an app only when it sees the app's activation policy as Regular, at launch or through a later policy change. `crates/torchsnap-app/src/main.rs` starts GPUI with `WindowingRequest::Headless`, which sets Accessory before the run loop, and `packaging/macos/Info.plist.in` sets `LSUIElement=1`, so a bundled build starts as Accessory too; yabai never attaches. The Tauri build launched Regular and set Accessory only in its `setup` (`src-tauri/src/lib.rs` on `main`), which made it work by accident.

## Suggested fix

Change the activation policy at runtime so yabai sees a change (a small function in `crates/torchsnap-platform/src/macos`, called from app start or window opening, test first through the platform seam), then confirm with yabai on a test instance. Which variant is Jakob's choice (asked in asqr): a short Regular-then-Accessory toggle at launch (the Tauri behaviour; may flash a Dock icon at start), or Regular while a normal window is open (Dock icon and Cmd-Tab while Settings and the other windows are open). Measure whether a same-tick toggle suffices before choosing a delay.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
