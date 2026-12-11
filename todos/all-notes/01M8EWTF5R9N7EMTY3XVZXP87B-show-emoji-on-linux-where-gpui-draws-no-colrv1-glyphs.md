---
title: "Show emoji on Linux, where GPUI draws no COLRv1 glyphs"
kind: bug
component: platform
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

The screenshot harness and the app now draw emoji with the shipped, renamed copy of the bitmap (CBDT) `NotoColorEmoji.ttf` of `googlefonts/noto-emoji` (see Done).

## Decisions

- 2026-12-10, Jakob: the first Linux release ships the bitmap Noto Color Emoji as a fallback.
- 2026-12-10, Jakob (asqr): embed it like Inter, under its own family name, and register it at start; nothing is installed. Carried out in the plan's order, after the foundations.

- 2026-12-11, Jakob (asqr): the font is not embedded. It is a resource file next to the mascots, found through the resource lookup (ADR 78), registered at start on Linux only; a missing file means no emoji and one log line.

## Done (branch step5-platforms)

- `assets/fonts/TorchsnapEmoji.ttf`: the CBDT `NotoColorEmoji.ttf` of release `v2026-09-24-unicode18_0` (version 2.057), name IDs 1, 3, 4 and 6 set to "Torchsnap Emoji" (the file has no name IDs 16 and 17). OFL text in `assets/fonts/NotoColorEmoji-OFL.txt`, which names no Reserved Font Name; entry in `THIRD-PARTY-NOTICES`. The provenance is in the module comment of `crates/torchsnap-ui/src/assets.rs`.
- `ResourceName::EmojiFont` (`fonts/TorchsnapEmoji.ttf` in an install, `assets/fonts/TorchsnapEmoji.ttf` in a checkout); `torchsnap_ui::assets::load_emoji_font`, called in the platform start step on Linux; `window_root` names the family in `font_fallbacks` on Linux only; the screenshot harness reads the file from the checkout and no longer needs `/usr/local/share/torchsnap-test-fonts`.

## Remaining

- Run the app in the GNOME VM with Fedora's COLRv1 font still installed and check that 😀 🎉 👍🏽 🇩🇪 draw in colour. The approach was read in the sources and tested in the harness, not yet seen in the running app.
- The Linux package must copy `fonts/TorchsnapEmoji.ttf` into `share/torchsnap/` and carry `NotoColorEmoji-OFL.txt`. No Linux packaging recipe exists yet; it is part of todo 01M9FYQ1AQRSPYT5TRHR0ADQ75. The macOS bundle does not ship the font, and a test pins that.
- Limit: a grapheme whose first character the UI font covers stays text, such as ❤️ (U+2764 U+FE0F), ★ and ©; GPUI does not read the variation selector. Changing that needs GPUI.
- Preferring an installed font GPUI can draw is a separate todo.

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
