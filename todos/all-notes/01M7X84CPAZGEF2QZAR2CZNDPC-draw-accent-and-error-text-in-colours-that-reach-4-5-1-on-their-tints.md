---
title: "Draw accent and error text in colours that reach 4.5:1 on their tints"
kind: bug
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility]
---
# Draw accent and error text in colours that reach 4.5:1 on their tints

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (findings S1 and S2, range `542da996..93d8336a`). The brand orange and the error red are drawn as text, often on a faint tint of themselves, below the WCAG 4.5:1 floor for text, and the contrast tests in `crates/torchsnap-ui/src/theme/colors.rs` never check those pairs. The contrast fix of the first review (`08475c88`) covered the text tokens, the error colour on the surface and the focus ring only.

## Problem

Accent `#ff6900` (`colors.rs`, `accent`, both palettes) is a text colour at these sites:

- `crates/torchsnap-app/src/windows/console/rows.rs`, the operation chip "#12" (around line 523), 12 px;
- `crates/torchsnap-app/src/windows/settings/pages/gadgets.rs`, the pending-change line "will be installed..." (around 438), 12 px;
- `crates/torchsnap-ui/src/layout/banner.rs`, the action label of an Info banner (`tint` around 129, `text_color(tint)` around 152), 12 px semibold, on a fill of `tint.opacity(0.1)` (around 189-191);
- `crates/torchsnap-ui/src/controls/filter_pill.rs` (around 53 and 226), the label of an active untinted pill;
- `crates/torchsnap-ui/src/controls/badge.rs`, `Tone::Accent` text on `accent.opacity(0.15)` (around 30-35);
- `crates/torchsnap-ui/src/controls/shortcut_recorder.rs`, the rejected-key hint (around 469), 11 px on the surface.

Check `select.rs` (around 629) and `search_row.rs` (around 65) for text against icon use.

Ratios computed by the reviewer (light theme): accent on white 2.89:1, on accent at 10 % over white 2.59, at 15 % 2.45.

The error colour on its own tint: the Error banner's action label ("Retry" of the save-failure and start-failure banners, `banner.rs` as above with `tint = error`) is 3.99:1 in light (`#e7000b`) and 4.12:1 in dark (`#fb2c36`); the Error badge text on `error.opacity(0.15)` is 3.64 light and 3.90 dark. `required_pairs` (around 341-372) tests "error on surface" only.

Read in the code and computed, 2026-11-20.

## Impact

Short labels and buttons that low-vision users cannot read in the light theme, among them the only action of a failure banner.

## Suggested fix

- A text-accent token, a darker orange that reaches 4.5:1 on the surface and on its 10 % and 15 % tints in both palettes, used at every accent-as-text site above. `#ff6900` stays for fills and icons.
- The Error banner's action label in `text_primary` (the tint stays for the icon, the border and the hover fill), or in a darker error text token; the Error badge likewise.
- `required_pairs` gains, per theme: accent text on the surface, on accent at 0.1 and at 0.15; error on error at 0.1 and at 0.15.

The shade of the text orange changes how the brand colour reads and is the maintainer's call. He kept white on `#ff6900` at 2.89:1 on 2026-11-17 and the light warning badge at 2.13:1 on 2026-11-20 (decisions.md 20:26), so ask before choosing. Reviewer's recommendation: an orange near `#c2410c`, measured against the tints.

## Test

The new pairs in `every_required_pair_reaches_its_floor_unless_it_is_a_known_miss` are red today.

## Relations

- Relates to: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md), the accessibility plan this contrast work belongs to
