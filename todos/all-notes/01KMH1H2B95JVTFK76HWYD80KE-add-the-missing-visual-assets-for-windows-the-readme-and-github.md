---
title: "Add the missing visual assets for Windows, the README and GitHub"
kind: feature
component: project
horizon: someday
tags: [windows]
---
# Add the missing visual assets for Windows, the README and GitHub

Torchsnap's visual identity exists: the app icon (ADR 0029), the macOS tray template, the mascot set, and the favicons and OpenGraph image of torchsnap.app and the docs site. Still missing: a Windows tray icon, a README banner and a custom GitHub social preview. The Linux app icon is the todo "Choose and package the Linux app icon", and the Linux tray icon belongs to the StatusNotifierItem tray todo.

## Scope

- **Tray icon for Windows.** `assets/tray-icon/` holds the macOS tray template, and the tray of other platforms is the `unsupported` stub of `crates/torchsnap-platform`. Windows wants an `.ico` at 16x16 and 32x32.
- **README banner.** The README opens with text only.
- **GitHub social preview.** The repository uses GitHub's generated card (1280x640). torchsnap.app's `og.png` (torchsnap-web: `web/public/og.png`, built by `web/tools/build-og.tsx`) may serve as a base.

## Done when

- The three assets exist and are wired up: the tray icon in the Windows tray implementation, the banner in the README, the preview set in the GitHub repository settings.
- Generated assets follow the repository's asset rules (ADR 0030).

## Revisit when

A Windows release is prepared.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
