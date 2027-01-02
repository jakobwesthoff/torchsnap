# 26. Embed the fonts and the Heroicons

Date: 2026-04-05

## Status

Accepted

## Context

Torchsnap draws its text with two fonts and its symbols with an icon set.
The text font is Inter. Key caps, code and the developer console use a
monospace font, in which every character has the same width. The icons come
from the Heroicons, a free set of SVG files.

A released Torchsnap runs on computers without our repository, so these
files have to come with it. A font of the system could stand in for one of
them, as macOS brings the monospace font Menlo. But then the picture of a
window depends on the macOS that draws it. Some of our tests compare windows
with stored pictures, pixel by pixel, and would pass on one computer and
fail on the next.

## Decision

The font files and the Heroicons are compiled into the binary. They live in
the crate `torchsnap-ui`. The monospace font is Geist Mono, which is under
the SIL Open Font License 1.1.

Each font is embedded only in the weights and styles the app uses, such as
regular and semibold. The two fonts are registered with GPUI, the UI
framework, one after the other. So when a file of Geist Mono is refused,
Inter still works.

The build collects the icons itself: every SVG file in
`assets/heroicons/` of the crate gets into a table, under its name. Gadgets
name icons too, for example in their manifest (ADR 175). Such a name is only
looked up in the table and never used as a path, so a gadget can't reach a
file with it.

The emoji font of Linux is not embedded. It ships as a file of its own
(ADR 150).

## Consequences

- Apart from emoji on Linux, the binary draws text and icons without any
  file beside it.
- A new icon is a new SVG file in `assets/heroicons/`. Nothing else has to
  be changed.
- A new weight or style of a font needs its file and an entry in
  `FONT_FACES` or `MONO_FONT_FACES` in `assets.rs`. Without it, GPUI takes
  the nearest one there is.
- The licence texts of the fonts and the icons ship with Torchsnap
  (ADR 105).
