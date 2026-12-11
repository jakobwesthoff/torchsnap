---
title: "Show emoji on Linux, where GPUI draws no COLRv1 glyphs"
kind: bug
component: platform
status: needs-discussion
origin: implementation
tags: [gpui-rewrite]
---
# Show emoji on Linux, where GPUI draws no COLRv1 glyphs

Found on 2026-11-27 while giving the Linux screenshot harness emoji, and
rechecked against the source on 2026-12-04, after the GPUI update. With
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
  checkout `crates/gpui_wgpu/src/cosmic_text_system.rs`) marks a font as
  a colour font when it has a `COLR`, `CBDT` or `sbix` table
  (`has_color_glyphs`, about line 1186), and then rasterises it from
  `Source::ColorOutline(0)` (COLR version 0 layers) or
  `Source::ColorBitmap` (CBDT and similar), about line 536. A COLRv1-only
  font has neither, so the glyph still comes out empty. Up to Zed
  `faf8f0b6` the font counted as an emoji font only when its PostScript
  name was `NotoColorEmoji`; Zed `2ef6b6b4` (pinned since 2026-12-04)
  detects it from the tables, but COLRv1 stays unsupported. Read in the
  source at `2ef6b6b4`, not run on Linux.
- GTK, Firefox and Chrome draw the same font, since they bring renderers
  that read COLRv1.

The screenshot harness works around it: it registers the bitmap (CBDT)
`NotoColorEmoji.ttf` of `googlefonts/noto-emoji` (`2D/fonts/`, release
`v2026-09-24-unicode18_0`, OFL-1.1, about 10.7 MB), installed on mother
in `/usr/local/share/torchsnap-test-fonts/`
(`crates/torchsnap-ui/src/test_support/screenshot.rs`, `LINUX_EMOJI_FONT`).

## Decisions

- 2026-12-10, Jakob: the first Linux release ships the bitmap Noto Color Emoji as a fallback.
- 2026-12-10, Jakob (asqr): embed it like Inter, under its own family name, and register it at start; nothing is installed. Carried out in the plan's order, after the foundations.

## Approach

Without a change to GPUI, read in the 0.3.0 sources on 2026-12-10, not tried:

- Rename the CBDT `NotoColorEmoji.ttf` to a family of its own, such as "Torchsnap Emoji", with fontTools, as `crates/torchsnap-ui/src/assets.rs` did for Inter (name IDs 16/17). Its OFL-1.1 licence names no Reserved Font Name, so a renamed copy is allowed; the licence goes into the notices.
- Embed it with `include_bytes!` in the Linux build only (+10.7 MB) and register it in `load_fonts` next to Inter.
- Name it in `font_fallbacks` of the windows' root text style. GPUI tries the app's fallback chain for every grapheme the primary font lacks, before cosmic-text's own fallback (`gpui_renderer_wgpu-0.3.0/src/cosmic_text_system.rs`, `compute_run_spans`, `pick_covering_slot`), so Fedora's COLRv1 face of the same original name never gets a turn.
- Limit: a grapheme whose first character the UI font covers stays text, such as ❤️ (U+2764 U+FE0F), ★ and ©; GPUI does not read the variation selector. Changing that needs GPUI.
- Leaving the COLRv1 face out of the text system instead would need a patch: the Linux platform builds its `CosmicTextSystem` itself with all system fonts.

## Options

- Ship the CBDT `NotoColorEmoji.ttf` with the app and register it with
  GPUI's text system at start on Linux, as the harness does. Costs about
  10.7 MB in the package and an OFL-1.1 notice; the emoji set is the one
  shipped, not the system's.
- Teach GPUI's Linux rasteriser COLRv1 (an upstream change to Zed's
  `gpui_wgpu`, or a patch carried on the GPUI dependency), so the system font works
  and nothing ships.
- Check first how Zed itself shows emoji on Fedora, which may show a fix
  upstream already.

## Findings on Jakob's questions (2026-12-10)

Read in the crate sources of the locked versions, not run on Linux:

- No fix without patching GPUI. GPUI 0.3.0 rasterises emoji with swash
  0.2.10 (`gpui_renderer_wgpu-0.3.0/src/cosmic_text_system.rs`, about
  line 536), and swash reads only the version 0 base-glyph and layer
  records of `COLR` (`swash-0.2.10/src/scale/color.rs`, `layers`), plus
  CBDT and sbix bitmaps. GPUI's hooks (`TextSystem::add_fonts`,
  `TextStyle.font_fallbacks`, `CosmicTextSystem::new_without_system_fonts`)
  only add or choose fonts. Upstream: zed-industries/zed#42255 ("COLRv1
  color emoji fonts don't render properly", open, moved out of the zed
  repository on 2026-12-09) and PR #66365 (open), which carries a COLRv1
  painter of about 1,100 lines built on skrifa.
- An installed font can be used first. At start, scan the system fonts
  that cover U+1F600 (GPUI's text system already scans them with fontdb)
  and accept one that has a `CBDT` or `sbix` table, or a `COLR` table
  with version 0 base-glyph records (`ttf-parser` is in `Cargo.lock`).
  Register the shipped CBDT font only when none passes, so two faces
  named "Noto Color Emoji" never compete in cosmic-text's fallback by
  family name. Estimated 60 to 80 lines with tests. The shipped font
  stays in the package either way, since Fedora ships COLRv1 only.

Suggested order: ship and register the CBDT font in the first release;
the detection in step 2. Not decided yet.

## Tried in the GNOME VM (2026-12-10)

A debug build of the app in the Fedora 45 GNOME VM, the emoji placed in a string setting that the Settings page shows (the global shortcut and its error text):

- System fonts only (Fedora's COLRv1 `Noto-COLRv1.ttf`): 😀 🎉 👍🏽 🇩🇪 draw nothing, with their advance width kept, so blank space and no tofu. ❤️ draws as the monochrome text heart, ★ as a text glyph.
- The CBDT `NotoColorEmoji.ttf` in `~/.local/share/fonts` next to the system font: no change. Both faces are named "Noto Color Emoji", and the COLRv1 one wins (`fc-match` returns it too).
- The CBDT font with the system COLRv1 file moved away: 😀 🎉 draw in colour, 👍🏽 as one thumb in the skin tone, 🇩🇪 as one flag. ❤️ stays the monochrome text heart, so the variation selector U+FE0F does not send it to the emoji font. ZWJ sequences were not tried.
- At scale 2, 1.5 and 1.25 the colour emoji are sharp.

So the shipped font must win over a system face of the same family name, which a font added next to the system fonts does not do by itself. Whether `TextSystem::add_fonts` behaves differently from the fontconfig case was not tried. Options: give the shipped font its own family name and name it in `font_fallbacks`, or leave a COLRv1-only face out of the fonts the text system loads.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md)
