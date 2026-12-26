---
title: "Add the missing visual assets for Windows and the README"
kind: feature
component: project
horizon: someday
tags: [windows]
---
# Add the missing visual assets for Windows and the README

Torchsnap's visual identity exists: the app icon (ADR 0029), the macOS tray template, the mascot set, the favicons and OpenGraph image of torchsnap.app and the docs site, and a custom social preview of the GitHub repository. Still missing: a Windows tray icon and perhaps a README banner. The Linux tray icon belongs to the StatusNotifierItem tray todo.

## Scope

- **Tray icon for Windows.** `assets/tray-icon/` holds the macOS tray template, and the tray of other platforms is the `unsupported` stub of `crates/torchsnap-platform`. Windows wants an `.ico` at 16x16 and 32x32.
- **README banner.** The README opens with the Snappy emblem and "Light. Find. Launch.". Decide whether that is enough. `assets/showcase/showcase.png` exists and is not used in the README.

## Done when

- The tray icon exists and the Windows tray implementation uses it. The README has a banner, or the emblem is accepted as one.
- Generated assets follow the repository's asset rules (ADR 0030).

## Revisit when

A Windows release is prepared.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
