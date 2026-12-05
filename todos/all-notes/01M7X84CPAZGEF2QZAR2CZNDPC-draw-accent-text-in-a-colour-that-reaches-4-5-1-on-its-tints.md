---
title: "Draw accent text in a colour that reaches 4.5:1 on its tints"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility]
---
# Draw accent text in a colour that reaches 4.5:1 on its tints

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (findings S1 and S2, range `542da996..93d8336a`); rewritten on 2026-11-29. The brand orange is drawn as text, often on a faint tint of itself, below the WCAG 4.5:1 floor for text. The error half of the finding is done: `error_text` is red step 11 (ADR 0108, round 45b of the rewrite), and the error banner, the danger badge and the error label use it. A naming plan will rename `error_text` to `danger_text`; nothing to do here for that.

## Problem

No accent-text token exists in `crates/torchsnap-ui/src/theme/colors.rs`: `palette.accent` (accent step 9) is both the fill and the text colour. It is still drawn as text at these sites (found with `rg accent` on 2026-11-29, line numbers drift):

- `crates/torchsnap-app/src/windows/console/rows.rs` (around line 517), the operation chip "#12";
- `crates/torchsnap-ui/src/layout/banner.rs` (line 160), the text and tint of an Info banner, whose action label sits on a fill of the tint at 10 %;
- `crates/torchsnap-ui/src/controls/filter_pill.rs` (line 54), the label of an active untinted pill;
- `crates/torchsnap-ui/src/controls/badge.rs` (lines 35 and 49), `Tone::Accent` text on the accent tint;
- `crates/torchsnap-ui/src/controls/shortcut_recorder.rs` (around line 468), the rejected-key hint;
- `crates/torchsnap-ui/src/text/label.rs` (line 79), `LabelTone::Accent`.

The pending-change line of `crates/torchsnap-app/src/windows/settings/pages/gadgets.rs` ("will be installed...") named in the review no longer draws accent text at the place it had; check whether it moved before listing it again. `select.rs` and `search_row.rs` were to be checked for text against icon use.

Ratios computed by the reviewer for the old `#ff6900` (light theme): accent on white 2.89:1, on accent at 10 % over white 2.59, at 15 % 2.45. The accent has since moved to the Radix scale (ADR 0108), so the ratios have to be measured again for the current step 9, and `required_pairs` in `colors_tests.rs` pins the pairs that fall short today (white on accent 9 is one of them). Read in the code, 2026-11-29.

## Impact

Short labels and buttons that low-vision users cannot read in the light theme.

## Suggested fix

- A text-accent token, a darker orange that reaches 4.5:1 on the surface and on its 10 % and 15 % tints in both palettes, used at every accent-as-text site above. The accent at step 9 stays for fills and icons. The Radix scale offers accent step 11 as the candidate, as danger 11 did for error text.
- `required_pairs` gains, per theme: accent text on the surface, on accent at 0.1 and at 0.15.

The shade of the text orange changes how the brand colour reads and is the maintainer's call. He kept white on the accent at 2.89:1 on 2026-11-17 and the light warning badge at 2.13:1 on 2026-11-20 (decisions.md 20:26), so ask before choosing. Reviewer's recommendation: an orange near `#c2410c`, measured against the tints.

## Test

The new pairs in `every_required_pair_reaches_its_floor_unless_it_is_a_known_miss` are red today.

## Decision

Jakob, asqr round 94 (2026-11-29): accent text is orange step 11, as error
text is red 11; accent fills stay step 9.

## Relations

- Relates to: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md), the accessibility plan this contrast work belongs to
