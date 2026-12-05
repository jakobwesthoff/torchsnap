---
title: "Give the warning badge in the light theme enough contrast to read"
kind: bug
component: ui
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

## Variants compared (2026-12-01, rendered on Linux with the real renderer)

Text-on-fill contrast, the fill blended over `palette.surface`; floor for text 4.5:1. Amber steps (light / dark): 9 = #ffc53d / #ffc53d, 11 = #ab6400 / #ffca16, 12 = #4f3422 / #ffe7b3.

| Variant | Text | Fill | Light | Dark |
|---|---|---|---|---|
| A (before) | step 9 | step 9 at 15 % | 1.44 | 7.93 |
| B | step 11 | step 9 at 15 % | 4.20 | 8.17 |
| C | step 11 | step 9 at 28 % | 3.96 | 5.69 |
| D | step 11 | no fill, 1 px step 9 border | 4.49 | 11.48 |
| E | step 12 | step 9 at 15 % | 10.36 | 10.33 |

In the light theme amber step 11 never reaches 4.5 on an amber tint (4.50 at 5 % on pure white, 4.30 at 15 %, 4.04 at 28 %). Only step 12 (E) clears the floor; Jakob preferred the amber look of C. [All variants, light](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/variants-light.png); [C, light over dark](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/variant-c.png) (its dark half is the C look, which is not what was chosen for dark); the prototype that drew them: [variants-prototype.diff](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/variants-prototype.diff) (plain divs with the badge's metrics, not the real `Badge`).

## Decided (Jakob, asqr round 126, 2026-12-01)

- **Light theme: variant C**, amber step 11 text on a 28 % tint of step 9, for the tinted look ("Stale") and the compact look ("Broad access"). Contrast 3.96, under the 4.5 floor by decision, like the accent text (3.75 on its 15 % tint, round 94).
- **Dark theme: unchanged** (step 9 text on a 15 % tint, 7.93). Only the light theme changes, so the rule differs per theme.

## What to build

- `style::ink(Scale::Warning)` in `crates/torchsnap-ui/src/primitive/style.rs` and the tint strength in `colours` (`crates/torchsnap-ui/src/controls/badge.rs`) per theme: light step 11 text and 28 % tint for warning, dark as today. Banners use `ink` too; check what their warning text does and show it in the pictures.
- The compact badge (`Badge::filled`) takes one colour for text and tint and is given `palette.warning` (a fill colour, step 9) by its callers. It needs the text and the hue separately, or a `Scale`, about 10 lines plus its callers.
- `crates/torchsnap-ui/src/theme/colors_tests.rs`: test the warning badge pair; in light list it in `KNOWN_MISSES` at its measured ratio (about 3.96), so a change shows; in dark it must keep its floor.
- Linux references of the badges, the install review dialog (`settings-install-review-command-limits-*`) and any banner with a warning; a CHANGELOG entry under Changed.

## Evidence

- [R10, "Broad access" in the compact badge](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/R10.png) and [the whole picture](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/R10-full.png) (`badge-compact-light.png`).
- [R12, "Stale" in the warning badge](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/R12.png) and [the whole picture](_assets/01M8RP3E64JH0VQ4WQ4MCETZVD-give-the-warning-badge-in-the-light-theme-enough-contrast-to-read/R12-full.png) (`badge-warning-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "ja okay aber ich will varianten inklusive der aktuellen sehen und das dann abnicken"
- 2026-12-01, Jakob, asqr round 126: variant C in the light theme only; dark stays as it is.
