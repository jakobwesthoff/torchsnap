---
title: "Package and release Torchsnap for Windows"
kind: feature
component: project
status: needs-discussion
horizon: someday
origin: discussion
tags: [windows]
---
# Package and release Torchsnap for Windows

Everything that packages Torchsnap is macOS only: `packaging/macos/` (`Info.plist.in`, entitlements, `dmg-settings.py`, the resource manifest and the path allowlist), `just/bundle.just` and `just/sign.just`, `tools/bundle-app`, `tools/verify-bundle`, `tools/build-dmg` and `tools/notarize`. The release is a local run of `just release-build` and `just release-publish` (ADR 0024). `packaging/helpers.toml` lists the helper executables with a code signing identifier each, a macOS notion.

## What Windows needs

- A package format and its build recipe. The update todo for Windows names MSI and NSIS as installer formats with install modes; nothing is chosen.
- A layout for the executable, the helpers and the resources that the Windows install layout todo can find.
- Code signing for Windows, and a decision whether Windows releases are built on a developer machine like the macOS ones or in CI.
- The icon and tray assets of [Add the missing visual assets for Windows, the README and GitHub](01KMH1H2B95JVTFK76HWYD80KE-add-the-missing-visual-assets-for-windows-the-readme-and-github.md).
- A Windows archive and feed entry in `tools/release-feed`.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
