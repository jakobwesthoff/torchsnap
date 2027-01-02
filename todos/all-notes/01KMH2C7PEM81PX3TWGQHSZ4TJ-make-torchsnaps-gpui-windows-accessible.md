---
title: "Make Torchsnap's GPUI windows accessible"
kind: plan
component: ui
tags: [accessibility, ux, gpui-rewrite]
---
# Make Torchsnap's GPUI windows accessible

Torchsnap should be usable by people who rely on screen readers, keyboard-only navigation, high contrast or reduced motion. ADR 0038 sets the rule for the GPUI build: accessibility is best effort, and every gap that cannot be closed cheaply becomes a todo tagged `accessibility` that points here. This plan holds the state of the whole effort and the areas that have no todo of their own. The gap todos are the steps; they carry the *Part of* line.

## What is done

State of 2026-11-16, from a pass over the code (no VoiceOver was used for any of it, see the VoiceOver todo):

- Every interactive component of `crates/torchsnap-ui` sets a role and a name through `a11y.rs`, is a tab stop, shows a focus ring from the keyboard and activates on Space and Enter (ADR 0038). Every window has a tab-order test.
- Static text is exposed to assistive technology (`crates/torchsnap-ui/src/a11y_text.rs`). Page, section and welcome page titles are headings.
- Text fields expose their text, caret, selection and placeholder, the launcher names the selected result as the field's active option, the console list is one tab stop with a keyboard selection, and segmented controls and the settings sidebar are one tab stop with arrow keys.
- Reduced motion is read from the platform (`reduce_motion` in `crates/torchsnap-ui/src/theme/mod.rs`).

## Areas without a todo of their own

- High contrast: test with the macOS "Increase contrast" setting. Borders with low opacity may vanish.
- Contrast ratios: the tests in `crates/torchsnap-ui/src/theme/colors_tests.rs` pin the text, error and focus ring colours of both palettes against WCAG AA (4.5:1 for normal text, 3:1 for the ring). Since `eb44662a6` the muted text, error and focus colours take fixed Radix steps. `KNOWN_MISSES` there lists the pairs that stay below their floor: the placeholder on the surface in both themes, the white label on the accent and danger fills, the amber warning colour, the light success text on the selection and the subtle card, the light accent text (3.553 to 4.395) and the text of a tinted accent button in light (3.186 to 3.987), which stays that way by decision.
- Colour independence: no information carried by colour alone (an error state needs text or an icon next to the red).

## Rules for the work

- A gap found while building a window is filed with the tag `accessibility` and a *Part of* line to this plan, not fixed on the side unless it is cheap.
- A fix that changes what a component tells GPUI gets a test that shows the role, label or value; GPUI builds the accessibility tree only while assistive technology is connected, so the tests cannot read the tree.
