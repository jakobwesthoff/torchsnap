---
title: "Raise the light theme's muted text, focus ring and accent label to WCAG contrast"
kind: bug
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility]
---
# Raise the light theme's muted text, focus ring and accent label to WCAG contrast

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S1-1, at `542da996`). Several colour pairs of the light theme fail WCAG contrast, and no test pins any ratio. The muted text and focus ring can be fixed now; the accent pair touches the brand orange and needs Jakob's call, hence `needs-discussion`.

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
- For Jakob: the primary button label on the brand orange. Options are a darker accent fill, or dark text on the orange.
- Add a unit test in `theme/colors.rs` asserting contrast of every text token on its surfaces >= 4.5 and of the focus ring >= 3, for both palettes.

Changed colours change the visual references; regenerate them with `just test-visual-update` and review the PNGs.

## Relations

- Relates to: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md), which lists contrast only as an unmeasured check
