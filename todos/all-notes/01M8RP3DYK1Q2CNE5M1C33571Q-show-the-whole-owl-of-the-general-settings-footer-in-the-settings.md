---
title: "Show the whole owl of the General settings footer in the settings-general-footer picture"
kind: bug
component: ui
horizon: next
origin: review
tags: [rendering, gpui-rewrite]
---
# Show the whole owl of the General settings footer in the settings-general-footer picture

In `settings-general-footer` (light and dark) the mascot in the page footer is cut off by the bottom edge of the window: only the owl's head and eyes show. A scrollbar thumb is still visible at the right edge, so the page scrolls further. Linux shows the same (checked by the lead). Severity: fault, sure.

The scene's own doc says the opposite: "The window is tall enough to show the whole page, with the footer below the About section" (`settings_general_footer` in `crates/torchsnap-app/src/windows/settings/screenshots.rs`, around line 549).

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## Problem

The scene draws the window at `WINDOW_SIZE.1 + 360.0` high (`check_named("general-footer", "general", ...)`), where `WINDOW_SIZE` is 720 x 520 (`crates/torchsnap-app/src/windows/settings/mod.rs`). The footer is the last child of the General page (`footer` with `self.emblem` and the build line, `crates/torchsnap-app/src/windows/settings/pages/general.rs` around line 549). Read from the picture and the code, not measured: the page plus the owl is taller than 880 px, so the extra 360 px is too small, which also explains the visible scrollbar.

## To find out

- Whether the scene is simply too short (raise its height or measure the page) or whether the page measures its footer wrong so it never fits.
- A test that fails when the footer's bottom lies below the window in this scene, so a page that grows cannot cut the owl again.

## Evidence

- [R06, the owl cut at the bottom](_assets/01M8RP3DYK1Q2CNE5M1C33571Q-show-the-whole-owl-of-the-general-settings-footer-in-the-settings/R06.png) and [the whole picture](_assets/01M8RP3DYK1Q2CNE5M1C33571Q-show-the-whole-owl-of-the-general-settings-footer-in-the-settings/R06-full.png) (`settings-general-footer-light.png`; the red frame in the picture is the review's mark).
- [R07, dark](_assets/01M8RP3DYK1Q2CNE5M1C33571Q-show-the-whole-owl-of-the-general-settings-footer-in-the-settings/R07.png) and [the whole picture](_assets/01M8RP3DYK1Q2CNE5M1C33571Q-show-the-whole-owl-of-the-general-settings-footer-in-the-settings/R07-full.png) (`settings-general-footer-dark.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen); no note.
