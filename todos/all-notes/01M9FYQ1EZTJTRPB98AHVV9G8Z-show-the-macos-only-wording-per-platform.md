---
title: "Show the macOS-only wording per platform"
kind: improvement
component: ui
status: blocked
origin: discussion
tags: [linux, ux]
---
# Show the macOS-only wording per platform

Several texts name macOS concepts that Linux does not have. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`, section 2). The todo on the Finder labels decides how those labels read; this todo carries out the same for the rest.

## Scope

- Welcome: "lives in your menu bar" (`crates/torchsnap-app/src/windows/welcome/pages.rs`, around line 44). The first Linux release has no tray, so the sentence is wrong there.
- Settings, General: "Show in Dock" and "Keeps the Torchsnap icon in the Dock ... and shows a menu bar" (`windows/settings/pages/general.rs`, around lines 70 and 383). The Dock model (`dock.rs`) has no meaning without `NSApplication`.
- Update window: "needs macOS", "This Mac cannot take the update" (`windows/update/words.rs`, around lines 111 to 113 and 143).
- The Finder labels belong to the todo linked below.

## Open questions

- The Linux wording of each text, and whether "Show in Dock" is hidden or replaced.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Depends on: [Decide how labels that name Finder read on Linux](01M9ATM3C8290YX8X7CW79MY5F-decide-how-labels-that-name-finder-read-on-linux.md)
