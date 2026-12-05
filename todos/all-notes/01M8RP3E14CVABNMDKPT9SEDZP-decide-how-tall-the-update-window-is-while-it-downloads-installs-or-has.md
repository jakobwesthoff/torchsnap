---
title: "Decide how tall the update window is while it downloads, installs or has failed"
kind: improvement
component: ui
status: needs-discussion
origin: review
tags: [rendering, gpui-rewrite, ux]
---
# Decide how tall the update window is while it downloads, installs or has failed

In `update-downloading-light` (and likewise Installing and the failed page) the update window is full size with the content in the top 150 px and about 85 percent of the window empty. There are no buttons at the bottom while it downloads. It looks as if one fixed window size serves every state. Severity: polish, confidence unsure: the states Available, Downloading, Failed and Ready share one window, so the empty space may be intended. Linux shows the same layout (checked by the lead).

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01)

`crates/torchsnap-app/src/windows/update/mod.rs` has `WINDOW_SIZE = (560.0, 480.0)` and `MINIMUM_SIZE = (460.0, 360.0)`, and the window opens with `centered_options(Self::ID, WINDOW_SIZE, MINIMUM_SIZE, cx)`. The states are drawn in `crates/torchsnap-app/src/windows/update/body.rs`, the pictures in `windows/update/screenshots.rs` at `WINDOW_SIZE`. The window therefore never adapts its height to the state.

## To discuss

- Whether the empty space is wanted (a steady window while the state changes, text that grows with release notes in the Available state) or whether the window should fit its content per state.
- If it should fit: the window resizes while a download runs, which may jump; what the other windows do.
- If it stays: what should fill the lower part (for example the release notes or a progress block) so it does not read as unfinished.

## Evidence

- [R08, the nearly empty window](_assets/01M8RP3E14CVABNMDKPT9SEDZP-decide-how-tall-the-update-window-is-while-it-downloads-installs-or-has/R08.png) and [the whole picture](_assets/01M8RP3E14CVABNMDKPT9SEDZP-decide-how-tall-the-update-window-is-while-it-downloads-installs-or-has/R08-full.png) (`update-downloading-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "muss diskutiert werden"
