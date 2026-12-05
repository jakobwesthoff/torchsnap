---
title: "Revisit the dark selection colour with the variants of the last round if the warm grey does not hold up"
kind: improvement
component: ui
horizon: someday
origin: discussion
tags: [ux, gpui-rewrite]
---
# Revisit the dark selection colour with the variants of the last round if the warm grey does not hold up

On 2026-12-01 Jakob chose a warm grey for the selected row and the open sidebar section in dark mode (asqr rounds 108, 113 and 114). He asked to keep the variants of the last round, so that another round can start from them should he come to dislike the colour.

## The variants of the last round (asqr round 114)

Each shows the whole launcher in dark mode with Safari selected; contrast is the fill against the surface `#191919` (the old neutral 4 was 1.23). The blends are `base.blend(accent(n).opacity(a))` in the dark scales. Rendered on Linux (the fills are the same on the Mac, the text's antialiasing is not).

| Variant | Recipe | Hex | Contrast |
|---|---|---|---|
| [Warm grey, light (chosen 2026-12-01)](_assets/01M8RR1SSBSBDP7DRHB83KQZ7G-revisit-the-dark-selection-colour-with-the-variants-of-the-last-round/launcher-dark--w-n6-a6-20.png) | neutral 6 + accent 6 at 20 % | `#433931` | 1.56 |
| [Desaturated orange](_assets/01M8RR1SSBSBDP7DRHB83KQZ7G-revisit-the-dark-selection-colour-with-the-variants-of-the-last-round/launcher-dark--d-a6-s50.png) | accent 6 with half its saturation | `#4f3722` | 1.59 |
| [Warm grey, mild](_assets/01M8RR1SSBSBDP7DRHB83KQZ7G-revisit-the-dark-selection-colour-with-the-variants-of-the-last-round/launcher-dark--w-n5-a9-5.png) | neutral 5 + accent 9 at 5 % | `#3b3430` | 1.44 |
| [Tinted accent](_assets/01M8RR1SSBSBDP7DRHB83KQZ7G-revisit-the-dark-selection-colour-with-the-variants-of-the-last-round/launcher-dark--t-a5-50.png) | neutral 4 + accent 5 at 50 % | `#402915` | 1.29 |
| [Tinted accent](_assets/01M8RR1SSBSBDP7DRHB83KQZ7G-revisit-the-dark-selection-colour-with-the-variants-of-the-last-round/launcher-dark--t-a5-65.png) | neutral 4 + accent 5 at 65 % | `#47290f` | 1.33 |
| [Tinted accent](_assets/01M8RR1SSBSBDP7DRHB83KQZ7G-revisit-the-dark-selection-colour-with-the-variants-of-the-last-round/launcher-dark--t-a4-50.png) | neutral 4 + accent 4 at 50 % | `#382515` | 1.21 |
| [Tinted accent](_assets/01M8RR1SSBSBDP7DRHB83KQZ7G-revisit-the-dark-selection-colour-with-the-variants-of-the-last-round/launcher-dark--t-a4-65.png) | neutral 4 + accent 4 at 65 % | `#3c240f` | 1.22 |
| [Tinted accent](_assets/01M8RR1SSBSBDP7DRHB83KQZ7G-revisit-the-dark-selection-colour-with-the-variants-of-the-last-round/launcher-dark--t-a6-50.png) | neutral 4 + accent 6 at 50 % | `#482f1b` | 1.42 |

- [All 20 variants of round 113 side by side](_assets/01M8RR1SSBSBDP7DRHB83KQZ7G-revisit-the-dark-selection-colour-with-the-variants-of-the-last-round/overview-all-variants.png) (selected row over an unselected one, 2x), including neutral 6 (`#3a3a3a`, 1.55), blue 4 to 6 and accent 3.
- Findings of that run: accent steps 3 to 5 stay dark over neutral 4 (1.16 to 1.33) and accent 4 barely changes lightness with its opacity; no fill reaches 3:1 (neutral 9 would, too bright behind text), so the accent bar carries the 3:1 cue; the text on every variant passed the contrast tests.
- The scripts that rendered them (one build, the fill picked by environment variables) are in the Linux session's logbook, `design/dark-selection/make-round2.py` and `round2-candidates.py`; the full table is `design/dark-selection/round2/table.md` there.

## Revisit when

Jakob dislikes the warm grey after using it, or the light theme's selection is reworked.

## Relations

- Relates to: [Give the selected row of a list and the open section of the settings sidebar more contrast in dark mode](01M8RJ7N06Q3QRN4SET0NARAHQ-give-the-selected-row-of-a-list-and-the-open-section-of-the-settings.md)
