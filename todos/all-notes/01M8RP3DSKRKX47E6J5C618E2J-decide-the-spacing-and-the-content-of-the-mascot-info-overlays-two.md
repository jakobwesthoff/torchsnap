---
title: "Decide the spacing and the content of the mascot info overlay's two scenes"
kind: bug
component: ui
horizon: next
status: needs-discussion
origin: review
tags: [rendering, gpui-rewrite]
---
# Decide the spacing and the content of the mascot info overlay's two scenes

In the picture `launcher-mascot-info-light`, the alt text of the mascot overlay is drawn on top of the faded search field: the placeholder "Type to search", the search icon and the caret show through behind the first line, so the two texts overlap. The first line of the text also sits very close to the top border of the short panel. Linux shows the same (checked by the lead). Severity: fault, sure.

The dark twin `launcher-mascot-info-over-results-dark` does not show it, but only because it is a different scene: it types the query "ca" and dims result rows behind the overlay, while the light scene has an empty query by design (`launcher_scene(Light, "", Some(LONG_ALT))` against `launcher_scene(Dark, "ca", Some(LONG_ALT))` in `crates/torchsnap-app/src/windows/launcher/screenshots.rs`, `launcher_mascot_info_light` and `launcher_mascot_info_over_results_dark`). The overlay is meant to dim what is behind it, not to let it read through.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## Cause (read in the code, 2026-12-01, not reproduced)

Jakob assumes the overlay background is translucent and has to be 100 % opaque. The code agrees: `MascotInfoOverlay::render` in `crates/torchsnap-app/src/shared/launcher_parts/mascot_info_overlay.rs` paints `.bg(style::tint(palette.surface, BACKDROP_OPACITY))` with `const BACKDROP_OPACITY: f32 = 0.9`, so 10 % of whatever lies under it shows. With an empty query that is the placeholder text, the search icon and the caret, which is exactly what the crop shows. The overlay is the last child of the launcher card, `absolute().inset_0()`, so it covers the search row.

The first line near the top border: the overlay centres the wrapped text (`items_center`, `justify_center`, 32 px side padding) in a card that is only as tall as the search row for an empty query. A long alt text then fills the card's height. Not measured whether the text overflows or just fits.

## Proposal

- Make the backdrop fully opaque (no tint, or `BACKDROP_OPACITY` of 1.0), and keep the fade of the whole overlay as it is. Check the rest of the overlay still reads as dimming something when rows lie under it.
- Cover the short-card case: a long alt text in a card with an empty query keeps room above its first line. Decide whether the card grows or the text gets vertical padding.
- Update the references of both themes. The two scenes show different content (empty query against "ca"); decide whether they should show the same one so the pair compares.
- A test that fails while a pixel of the search field shows through the overlay, for example by drawing the overlay over a high-contrast background.

## Done since (2026-12-02)

The overlay's backdrop is the surface colour at full opacity (`backdrop()` in `crates/torchsnap-app/src/shared/launcher_parts/mascot_info_overlay.rs`; `BACKDROP_OPACITY` is gone), with a unit test that its alpha is 1.0 in both themes; the search field and the result rows no longer show through (`launcher-mascot-info-*` updated). The fade of the whole overlay is unchanged.

## What remains (for Jakob)

- The short-card case: a long alt text in a card with an empty query sits close to the top border. In the light picture after the fix the text has about 20 px above and below; decide whether the card grows or the text gets vertical padding, or whether it is fine as it is.
- The two scenes show different content (empty query against "ca"); decide whether they should show the same so the light and dark pair compares.

## Evidence

- [R03, the text over the search field](_assets/01M8RP3DSKRKX47E6J5C618E2J-decide-the-spacing-and-the-content-of-the-mascot-info-overlays-two/R03.png) and [the whole picture](_assets/01M8RP3DSKRKX47E6J5C618E2J-decide-the-spacing-and-the-content-of-the-mascot-info-overlays-two/R03-full.png) (`launcher-mascot-info-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "ich nehme an wir haben hier einfach transparenz im overlay bg das muss einfach 100% opaque sein?"
