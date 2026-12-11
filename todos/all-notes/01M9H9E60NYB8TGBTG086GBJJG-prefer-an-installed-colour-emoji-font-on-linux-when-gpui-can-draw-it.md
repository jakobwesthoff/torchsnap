---
title: "Prefer an installed colour emoji font on Linux when GPUI can draw it"
kind: investigation
component: platform
status: needs-discussion
origin: discussion
tags: [linux, rendering]
---
# Prefer an installed colour emoji font on Linux when GPUI can draw it

Decided while designing emoji for Linux (step 5 of the Linux port,
2026-12-11): Torchsnap ships its own colour emoji font, the bitmap (CBDT)
Noto Color Emoji renamed to "Torchsnap Emoji", as a resource file and
names it as a font fallback on Linux. GPUI 0.3.0 cannot draw the COLRv1
Noto font that Fedora installs. Where a user has a colour emoji font GPUI
can draw, that font would match the rest of their desktop better than
ours.

## Context

GPUI's Linux text system draws colour glyphs from COLR version 0 layers
or from bitmaps (CBDT, sbix), not COLRv1. The shipped font stays the
fallback in every case.

## Options

- Keep the shipped font always. Same emoji on every Linux desktop.
- At start, look for an installed emoji font GPUI can draw (font config
  query for the emoji family, then check its tables for COLR version 0
  or CBDT) and name it before the shipped one. GPUI's text system already
  scans the system fonts with fontdb and `ttf-parser` is in `Cargo.lock`;
  estimated 60 to 80 lines with tests. The shipped font stays in the
  package either way, since Fedora ships COLRv1 only.

## Open questions

- Which installed fonts qualify on common distributions (Fedora, Ubuntu,
  Arch), and how often a user has one.
- Whether the detection is worth its code, given that a font that looks
  drawable may still render badly in GPUI.

## Relations

- Relates to: [Show emoji on Linux, where GPUI draws no COLRv1 glyphs](01M8EWTF5R9N7EMTY3XVZXP87B-show-emoji-on-linux-where-gpui-draws-no-colrv1-glyphs.md)
