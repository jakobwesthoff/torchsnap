---
title: "Keep the release notes in the update window while it downloads, installs or has failed"
kind: improvement
component: ui
origin: review
tags: [rendering, gpui-rewrite, ux]
---
# Keep the release notes in the update window while it downloads, installs or has failed

In `update-downloading-light` (and likewise Installing and the failed page) the update window is full size with the content in the top 150 px and about 85 percent of the window empty. There are no buttons at the bottom while it downloads. It looks as if one fixed window size serves every state. Severity: polish, confidence unsure: the states Available, Downloading, Failed and Ready share one window, so the empty space may be intended. Linux shows the same layout (checked by the lead).

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01)

`crates/torchsnap-app/src/windows/update/mod.rs` has `WINDOW_SIZE = (560.0, 480.0)` and `MINIMUM_SIZE = (460.0, 360.0)`, and the window opens with `centered_options(Self::ID, WINDOW_SIZE, MINIMUM_SIZE, cx)`. The states are drawn in `crates/torchsnap-app/src/windows/update/body.rs`, the pictures in `windows/update/screenshots.rs` at `WINDOW_SIZE`. The window therefore never adapts its height to the state.

## Decided (Jakob, asqr round 128, 2026-12-01)

The window keeps its fixed size, and the release notes stay in every state. While it downloads or installs, the progress stands at the top and the release notes below it, as in the Available state. After a failure the message stands above them. The window does not jump between states, and the space has a use: the user can read what comes while it loads. Rejected: a window that fits its content per state (it would shrink from full to small on "Install and Restart"); a small block centred vertically; leaving it as it is. Build it directly; Jakob sees the pictures when he reviews the work.

## What to build

- `crates/torchsnap-app/src/windows/update/body.rs`: the Downloading, Installing (`update-ready`) and Failed phases show the release notes block (the same one the Available phase builds from `model.notes()`, with its scroll view and "Copy release notes") under their own content. The notes live on the model, so every phase has them.
- Tests for each phase showing the notes; the Linux references `update-downloading-*`, `update-ready-*`, `update-failed-*`; a CHANGELOG entry under Changed.

## Evidence

- [R08, the nearly empty window](_assets/01M8RP3E14CVABNMDKPT9SEDZP-keep-the-release-notes-in-the-update-window-while-it-downloads-installs/R08.png) and [the whole picture](_assets/01M8RP3E14CVABNMDKPT9SEDZP-keep-the-release-notes-in-the-update-window-while-it-downloads-installs/R08-full.png) (`update-downloading-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "muss diskutiert werden"
- 2026-12-01, Jakob, asqr round 128: keep the size, release notes stay below the progress or the error; build directly.
