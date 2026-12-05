---
title: "Give the warning badge in the light theme enough contrast to read"
kind: bug
component: ui
status: needs-discussion
horizon: next
origin: review
tags: [rendering, gpui-rewrite, accessibility, ux]
---
# Give the warning badge in the light theme enough contrast to read

In the light theme the warning badges are hard to read: "Broad access" in `badge-compact-light` is yellow-orange text on a pale yellow fill, and "Stale" in `badge-warning-light` is pale yellow text on a pale yellow fill. The same "Broad access" badge in the install review dialog (`settings-install-review-command-limits-light.png`) is equally faint. Severity: fault, sure. Not compared on Linux.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified both findings on the crops) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01)

- `style::ink(Scale::Warning)` in `crates/torchsnap-ui/src/primitive/style.rs` takes amber step 9 for the text and for the hue, while every other scale reads its text from step 11. `colours` in `crates/torchsnap-ui/src/controls/badge.rs` then puts that text on a 15 % tint of the same step 9. So the text is the fill's own colour at full strength on a faint copy of it.
- The compact look (`Badge::filled`, the "Broad access" tag) is given the palette's `warning` colour by the caller and draws it as 10 pt text on a faint tint of itself (`badge_compact` in `crates/torchsnap-ui/tests/visual/stories/base_controls.rs`).
- `crates/torchsnap-ui/src/theme/colors_tests.rs` lists "light warning on surface" at 1.538 as a known miss: "the amber `warning` is a fill colour, not a text one". Badges nevertheless use it as text. The floor for text is 4.5:1.

## To discuss

Jakob wants to see variants, the current one included, and approve one. Prepare a comparison picture (asqr) of the warning badge, tinted and compact, in light and dark, with the contrast ratio of each variant: the current amber step 9, a darker amber text step on the same tint, a darker tint, and an outlined look. Then decide, and have a test hold the chosen ratio (4.5:1 for the text) so it cannot slip back; the known-miss entry for the warning text goes away when it is fixed.

## Evidence

- [R10, "Broad access" in the compact badge](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/R10.png) and [the whole picture](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/R10-full.png) (`badge-compact-light.png`).
- [R12, "Stale" in the warning badge](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/R12.png) and [the whole picture](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/R12-full.png) (`badge-warning-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "ja okay aber ich will varianten inklusive der aktuellen sehen und das dann abnicken"
