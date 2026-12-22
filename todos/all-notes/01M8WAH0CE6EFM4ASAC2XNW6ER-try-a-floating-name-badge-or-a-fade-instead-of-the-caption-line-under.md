---
title: "Try a floating name badge or a fade instead of the caption line under the emoji grid"
kind: improvement
component: ui
status: needs-discussion
horizon: someday
origin: discussion
tags: [ux, rendering, gpui-rewrite]
---
# Try a floating name badge or a fade instead of the caption line under the emoji grid

The emoji picker (`gadgets/app-torchsnap-emoji-picker/src/lib.rs`) names the selected emoji in a 28 pt caption line under its grid (`:seal:  seal`, the query's letters marked). On 2026-12-02 Jakob was bothered by the grid's cut-off last row right above that line. Asqr rounds 162 and 163 showed mocks of many fixes; he chose "fit rows, square" (whole rows fill the grid's height, cells stay square, the extra height becomes row spacing), built as a renderer rule for every grid. He asked for this todo to keep the variants he did not dismiss, "for future possible iterations, should we want to change it again".

## The variants kept

All pictures show the same scene: 96 emoji, query `:sea`, the seal selected, in a launcher of 420 pt grid height.

- **Fade, made visible** ("maybe"): the grid's bottom 48 pt fade into the surface over a cut row; at the end of the list the fade is gone, since nothing is below. At the real window height only about a quarter row is cut, so the fade is hard to see unless the grid is scrolled. [Light](_assets/01M8WAH0CE6EFM4ASAC2XNW6ER-try-a-floating-name-badge-or-a-fade-instead-of-the-caption-line-under/fade-clear-light.png), [scrolled to the end](_assets/01M8WAH0CE6EFM4ASAC2XNW6ER-try-a-floating-name-badge-or-a-fade-instead-of-the-caption-line-under/fade-clear-end-light.png). Cost: about 40 lines in the renderer plus a `fade_edge` field on the grid (WIT, SDK, host check) and a gradient the renderer draws in the surface colour.
- **Specimen label** ("could be something we iterate on"): a capsule fixed in the lower left of the grid area: the emoji at 28 pt in a circle tinted with the accent's step 3, `:seal:` in medium weight with the marked letters, the name muted; a 1 pt edge in the accent's step 6 and a tight two-layer shadow. The tint of the circle is very faint behind a pale emoji. [Light](_assets/01M8WAH0CE6EFM4ASAC2XNW6ER-try-a-floating-name-badge-or-a-fade-instead-of-the-caption-line-under/badge-specimen-light.png), [dark](_assets/01M8WAH0CE6EFM4ASAC2XNW6ER-try-a-floating-name-badge-or-a-fade-instead-of-the-caption-line-under/badge-specimen-dark.png).
- **Tab** ("interesting idea"): a tab growing out of the footer's top hairline at the lower left, rounded at the top, open into the footer; the hairline runs up and around it. It belongs to the launcher frame, not to the gadget, so the launcher would have to get the selected emoji from the gadget: the subject of the footer-bar todo. [Light](_assets/01M8WAH0CE6EFM4ASAC2XNW6ER-try-a-floating-name-badge-or-a-fade-instead-of-the-caption-line-under/badge-tab-light.png), [dark](_assets/01M8WAH0CE6EFM4ASAC2XNW6ER-try-a-floating-name-badge-or-a-fade-instead-of-the-caption-line-under/badge-tab-dark.png).

Dismissed by Jakob: the overlay bar, the tooltip pill at the selection, the preview panel, the scrim, the sticker and the coat-check ticket.

## Decided

- Selecting a cell under a badge (Jakob, round 164): the grid gets a bottom inset of the badge's height plus its gap, and scrolling to the selection treats that strip as not visible. Moving the selection onto a cell under the badge scrolls the grid until the cell sits above it, and at the end of the list the inset lets the last row scroll clear. The badge never moves. Rejected: a badge that jumps to the other corner while the selection is under it.

## What a badge needs

The gadget tree cannot keep anything floating over a scrolling grid today. The smallest addition the mock agent found: an anchored child on a container (for example `anchored: { bottom_left, inset }` on `DivProps`: WIT field, SDK builder, host check, renderer, about 60 lines plus tests) and a bottom inset on the grid props (about 8 lines). With both, the badge lives in the gadget's tree. The tab instead needs the launcher footer to show gadget content. The mock code is kept as [mock-code.patch](_assets/01M8WAH0CE6EFM4ASAC2XNW6ER-try-a-floating-name-badge-or-a-fade-instead-of-the-caption-line-under/mock-code.patch) (reference only; it drew the badges in the host with fixed text).

## Revisit when

The fit-rows grid turns out not to be enough, or the footer-bar todo is decided.

## Relations

- Relates to: [Work out how a gadget view could put its own content into the launcher's footer bar](01M8VQYVHEXQCNHJ6NJKVTN91T-work-out-how-a-gadget-view-could-put-its-own-content-into-the-launchers.md)
