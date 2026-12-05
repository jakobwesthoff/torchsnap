---
title: "Raise the light theme's muted text and focus ring to WCAG contrast"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility]
---
# Raise the light theme's muted text and focus ring to WCAG contrast

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S1-1, at `542da996`). Several colour pairs of the light theme fail WCAG contrast, and no test pins any ratio. The muted text, the placeholders and the focus ring get fixed; the primary button label stays as it is (decision below).

## Problem

`crates/torchsnap-ui/src/theme/colors.rs` (light palette around lines 95-115, dark from about 118). Ratios computed on 2026-11-17 (the lead recomputed the first three):

| Pair | Ratio | Needs |
|---|---|---|
| light `text_muted` / `placeholder` #99a1af on #ffffff | 2.60:1 | 4.5 (text) |
| `on_accent` white on `accent` #ff6900 (primary button label) | 2.89:1 | 4.5 (3 for large text) |
| white on `error` #fb2c36 | 3.81:1 | 4.5 |
| `focus_ring` #ff6900 on white | 2.89:1 | 3 (WCAG 1.4.11) |
| dark `placeholder` #6a6c75 on #1c1c1e | 3.25:1 | 4.5 |

`text_muted` carries real content, not only disabled state: `layout/hint_bar.rs:170`, `layout/row.rs:118`, `layout/section.rs:89`, `list/list_row.rs:132`, `layout/sidebar.rs:338`, `controls/key_cap.rs:75`. The only contrast code in the crate is a test helper in `controls/filter_pill.rs` (around line 276).

## Impact

Hint bar and row descriptions are hard to read for low-vision users in light mode, and the keyboard focus ring is barely visible on white cards. ADR 0085 makes accessibility best effort with every gap tracked; this is one with numbers.

## Suggested fix

- Ready: darken light `text_muted` and `placeholder` (for example gray-500 #6a7282, 4.84:1) and the dark `placeholder`; give the focus ring at least 3:1 on both surfaces (for example orange-600 #f54a00, about 3.8:1 on white).
- Add a unit test in `theme/colors.rs` asserting contrast of every text token on its surfaces >= 4.5 and of the focus ring >= 3, for both palettes, with `on_accent` on `accent` listed as the one accepted exception and the reason next to it.

Changed colours change the visual references; regenerate them with `just test-visual-update` and review the PNGs.

## Decisions

- 2026-11-17, Jakob (asqr 01M7MRKMHFPWC1WM4X118Y1THH, after seeing the three variants rendered, `plans/design-renders/2026-11-17/` in the rewrite logbook): the primary button keeps its white label on the brand orange #ff6900 (2.89:1). Dark text on the orange (5.08:1) and white on #f54a00 (3.58:1) were shown and not taken. The white-on-`error` pair (3.81:1) is not part of that decision and gets fixed like the muted text.

- 2026-11-17 21:52, Jakob (asqr 01M7NKVCW6BJJRF0HF0N4Q7SKF, from the renders in `plans/design-renders/2026-11-17-contrast/` of the rewrite logbook): light `text_muted` and `placeholder` #6e7787 (4.51:1 on white), white on `error` #e7000b (4.77:1), dark `placeholder` #818490 (4.57:1). The focus ring is not decided yet: #d94000 (4.48:1) is "immer noch nicht deutlich genug"; he wants a clearly darker ring and, for text fields, the ring drawn with a gap outside the field and a corner radius like the button's ring ("für textfelder muss da optisch padding rein, sonst sieht das furchbar aus und vielleicht roundness wie beim button?"). A second render round shows darker rings and the offset ring.

- 2026-11-17 21:59, Jakob (asqr 01M7NMQ9CNNTFNGHA72GQ3B35Q): light focus ring #9c3900 (7.00:1 on white); at text fields the ring sits 2 px outside the field with the corner radius grown by the offset. The dark ring stays open: #ff6900 cannot be seen around orange controls ("da müssen wir uns was anderes ausdenken"); a further render round decides it.

- 2026-11-17 22:05 and 22:06, Jakob (asqr 01M7NN33Y1SJGV81127BYWR9E9, 01M7NN98WHY9YFVH2T6CRMF24Q): the dark focus ring is #ffb86a (9.98:1 against the dark card), and in both themes the ring sits 2 px outside every control (button, switch, text field and the rest) with its corner radius grown by the offset, so the surface shows between control and ring. With the light #9c3900 this settles the focus ring; every colour of this todo is now decided.

## Relations

- Relates to: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md), which lists contrast only as an unmeasured check
