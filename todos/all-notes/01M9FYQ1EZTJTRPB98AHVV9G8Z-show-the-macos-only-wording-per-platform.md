---
title: "Show the macOS-only wording per platform"
kind: improvement
component: ui
status: needs-discussion
origin: discussion
tags: [linux, ux]
---
# Show the macOS-only wording per platform

Several texts name macOS concepts that Linux does not have. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`, section 2). The todo on the Finder labels decides how those labels read; this todo carries out the same for the rest.

## Decisions

- 2026-12-10, Jakob: the first Linux release keeps the macOS wording (Dock, menu bar, Finder and the like). The platform texts come later, done properly, possibly together with localisation; how is to be discussed.

## Scope

- Welcome: "lives in your menu bar" (`crates/torchsnap-app/src/windows/welcome/pages.rs`, around line 44). The first Linux release has no tray, so the sentence is wrong there.
- Settings, General: "Show in Dock" and "Keeps the Torchsnap icon in the Dock ... and shows a menu bar" (`windows/settings/pages/general.rs`, around lines 70 and 383). The Dock model (`dock.rs`) has no meaning without `NSApplication`.
- Update window: "needs macOS", "This Mac cannot take the update" (`windows/update/words.rs`, around lines 111 to 113 and 143).
- Welcome: the demo search shows macOS apps and paths (`/Applications/Ghostty.app`), seen in the GNOME VM on 2026-12-10.
- System Settings gadget: the Rescan row reads "Look for new and removed System Settings panes, as after a macOS update" (`crates/torchsnap-builtin-gadgets/src/system_preferences.rs`, around line 149), also on Linux. Seen in the GNOME VM on 2026-12-11.
- App Launcher on Linux: an app row's subtitle is the full path of its `.desktop` file, where macOS shows the app bundle's path. Seen in the GNOME VM on 2026-12-11.
- The Finder labels belong to the todo linked below.

## Open questions

- How the app picks a text per platform: a lookup per platform, or the same mechanism as a localisation (see the i18n todo).
- The Linux wording of each text, and whether "Show in Dock" is hidden or replaced.

## Relations

- Depends on: [Decide how labels that name Finder read on Linux](01M9ATM3C8290YX8X7CW79MY5F-decide-how-labels-that-name-finder-read-on-linux.md)
- Relates to: [Add an i18n framework early, with English as the only locale](01KMH1AH0J1C2CX7PA39RMP7K1-add-an-i18n-framework-early-with-english-as-the-only-locale.md), the same mechanism may carry both
