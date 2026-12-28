---
title: "Draw the tray icon for Windows"
kind: feature
component: project
horizon: someday
tags: [windows]
---
# Draw the tray icon for Windows

Torchsnap's visual identity exists: the app icon (ADR 0029), the macOS tray template, the mascot set, the favicons and OpenGraph image of torchsnap.app and the docs site, the README banner and a custom social preview of the GitHub repository. Still missing: a Windows tray icon. The Linux tray icon belongs to the StatusNotifierItem tray todo.

## Scope

- **Tray icon for Windows.** `assets/tray-icon/` holds the macOS tray template, Linux's `LinuxTray` shows nothing, and the tray of other platforms is the `unsupported` stub of `crates/torchsnap-platform`. Windows wants an `.ico` at 16x16 and 32x32.

## Done when

- The tray icon exists and the Windows tray implementation uses it.
- Generated assets follow the repository's asset rules (ADR 0030).

## Revisit when

A Windows release is prepared.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
