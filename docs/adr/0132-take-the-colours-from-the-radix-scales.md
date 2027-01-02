# 132. Take the colours from the Radix scales

Date: 2026-11-27

## Status

Accepted

## Context

Torchsnap's windows are drawn in a light and in a dark appearance. Code that
draws a control does not name a colour such as `#f76b15`. It names a role,
such as `text_muted` for a caption or `danger` for the fill of a button that
deletes something. The theme holds the colour of each role for both
appearances.

If each of these colours is picked by hand, nothing connects them. Two roles
end up with the same colour under different names, and changing one shade
means finding every place that was meant to match it.

## Decision

Every colour of the theme is a step of a colour scale from [Radix
Colors](https://github.com/radix-ui/colors). A scale is a row of twelve
shades of one colour. Torchsnap uses six scales and names each by its job:
`neutral`, `accent`, `danger`, `warning`, `success` and `info`. The accent,
for example, is Radix's orange.

**A step has the same job on every scale.** Steps 1 and 2 are backgrounds, 3
to 5 the fills of an element at rest, under the pointer and pressed. Steps 6
to 8 are borders, 9 and 10 the solid colour and its hover, and 11 and 12 are
text. Radix has separate values for light and dark, so a step keeps its job
in both. Step 12 is dark text on a light background and light text on a dark
one.

**A role is the same step in both appearances.** Roles that had the same
colour in both are one role. The exceptions are in dark mode:

- The surfaces sit one step higher, as the darkest steps make a window look
  too heavy.
- The selected row, and the selected section in the sidebar of Settings, are
  a warm grey. It is neutral 6 with a fifth of accent 6 over it. Plain grey
  is too close to the colour of the window, and the accent step alone turns
  brown there. In light mode both are a step of the accent.

Torchsnap has no setting for light or dark. Each window follows the
appearance of the system.

A row under the pointer has a role apart from the hover fill of other
elements. It is the fainter of the two in dark mode, so the row does not
look selected.

Shadows and the layer that dims a window behind a dialog are translucent and
take no step. Which step each role has is in `Colors::from_scales` in
`crates/torchsnap-ui/src/theme/colors.rs`.

**The values are copied into the repository.** They are the sRGB values,
with Radix's licence beside them in `crates/torchsnap-ui/src/theme/radix/`.
The values that Radix has for the wider display-p3 colour space are not
used.

The log levels in the developer console are steps too, except debug and
trace in dark mode, which are the text colour at a low opacity. The coloured
dots that tell its gadgets apart are no steps either. They stay colours from
Tailwind's palette. A few details have a fixed colour too: the band behind a
date in the console, the rim around the emblem on the General page, and the
snow. The snow lies over the desktop, which does not follow the appearance
of the window.

## Consequences

- Changing a value of a scale changes every role on that step, also the
  mixed grey of the selection.
- Some pairs of text and background have less contrast than the
  accessibility guideline WCAG asks for. White on the solid orange is one,
  and the light accent text on the window another. The tests in
  `theme/colors_tests.rs` list each such pair with its ratio, so a change of
  a colour shows there.
