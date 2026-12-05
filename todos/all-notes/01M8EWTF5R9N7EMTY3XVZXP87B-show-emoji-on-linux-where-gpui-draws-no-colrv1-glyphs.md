---
title: "Show emoji on Linux, where GPUI draws no COLRv1 glyphs"
kind: bug
component: platform
status: needs-discussion
origin: implementation
tags: [gpui-rewrite]
---
# Show emoji on Linux, where GPUI draws no COLRv1 glyphs

Found on 2026-11-27 while giving the Linux screenshot harness emoji. With
Fedora's default emoji font, GPUI draws every emoji as empty space, so the
Linux app would show no emoji on a stock Fedora desktop. Derived from
GPUI's code and the font file; not yet seen in a running Linux app, since
the app does not open a window on Linux yet.

## Problem

- Fedora's `default-fonts-core-emoji` requires
  `google-noto-color-emoji-fonts`, whose only file is
  `/usr/share/fonts/google-noto-color-emoji-fonts/Noto-COLRv1.ttf`. Its
  `COLR` table is version 1 with no version 0 base glyphs or layers, and
  the font has no bitmap tables.
- GPUI's Linux text system (`gpui_wgpu::CosmicTextSystem`, in the Zed
  checkout `crates/gpui_wgpu/src/cosmic_text_system.rs`) treats a font as
  an emoji font only when its PostScript name is `NotoColorEmoji`
  (`check_is_known_emoji_font`, about line 1202), and then rasterises
  colour from `Source::ColorOutline(0)` (COLR version 0 layers) or
  `Source::ColorBitmap` (CBDT and similar), about line 533. A COLRv1-only
  font has neither, so the glyph comes out empty.
- GTK, Firefox and Chrome draw the same font, since they bring renderers
  that read COLRv1.

The screenshot harness works around it: it registers the bitmap (CBDT)
`NotoColorEmoji.ttf` of `googlefonts/noto-emoji` (`2D/fonts/`, release
`v2026-09-24-unicode18_0`, OFL-1.1, about 10.7 MB), installed on mother
in `/usr/local/share/torchsnap-test-fonts/`
(`crates/torchsnap-ui/src/test_support/screenshot.rs`, `LINUX_EMOJI_FONT`).

## Options

- Ship the CBDT `NotoColorEmoji.ttf` with the app and register it with
  GPUI's text system at start on Linux, as the harness does. Costs about
  10.7 MB in the package and an OFL-1.1 notice; the emoji set is the one
  shipped, not the system's.
- Teach GPUI's Linux rasteriser COLRv1 (an upstream change to Zed's
  `gpui_wgpu`, or a patch carried on the GPUI dependency), so the system font works
  and nothing ships.
- Widen GPUI's emoji font check. It is one string comparison with a
  TODO of its own ("Include other common emoji fonts"), so any other
  colour emoji font, even one GPUI could rasterise, is drawn without
  colour today. This alone does not help with Fedora's font, which stays
  COLRv1; it matters if the app ships or picks another font.
- Check first how Zed itself shows emoji on Fedora, which may show a fix
  upstream already.

## Relations

- Relates to: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md)
