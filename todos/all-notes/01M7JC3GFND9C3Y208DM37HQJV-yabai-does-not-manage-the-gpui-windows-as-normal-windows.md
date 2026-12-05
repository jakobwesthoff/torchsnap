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

Not reproduced by the lead (2026-11-16). Known from the code: the settings window is opened with `WindowKind::Normal` and a transparent titlebar (`appears_transparent: true`, custom traffic-light position) in `crates/torchsnap-app/src/windows/settings/window.rs` (`options`); the app runs with the Accessory activation policy like the Tauri build, and Jakob's yabai has no rule for Torchsnap. The Tauri build's windows tiled for him (implied by his report).

First observation (2026-11-16 16:10, read-only `yabai -m query --windows` while Jakob's GPUI bundle from torchsnap-rewrite ran, no Torchsnap window visible): yabai lists one window of the app (`app: torchsnap`, empty title, `level: 0`, `layer: normal`, `is-visible: false`) with `has-ax-reference: false`, `role: ""`, `subrole: ""`, `can-resize: false`. A managed window such as Ghostty's shows `role: AXWindow`, `subrole: AXStandardWindow`, `has-ax-reference: true`. yabai manages only windows it can reach through the Accessibility API, so the missing AX reference is the likely cause. Not yet checked: the same query with the Settings window open, and which window this one is.

Hypotheses, unverified: yabai only manages windows whose accessibility role is `AXWindow` with subrole `AXStandardWindow` and that are resizable and on a normal level; the rewrite's own accessibility tree (`torchsnap_ui::a11y`) or GPUI's window setup may give the window a different subrole, or GPUI's style mask or collection behaviour may differ from Tauri's (tao) windows.

## Suggested fix

1. Get the facts: `yabai -m query --windows` for the GPUI settings window and for the Tauri 0.16 settings window (role, subrole, level, can-resize, is-floating, has-ax-reference), or the same attributes via the Accessibility Inspector, on a throw-away profile; do the same for the welcome, update and developer tools windows.
2. Compare with the Tauri window and fix the difference in the window setup (`shell/` window registry or `torchsnap-platform` macOS window code) so yabai treats them as standard windows; the launcher panel stays a non-activating panel on purpose.
3. A test on the platform side that a normal window reports `AXStandardWindow` (or whatever attribute turns out to matter).

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
