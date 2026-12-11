---
title: "Show emoji on Linux, where GPUI draws no COLRv1 glyphs"
kind: bug
component: platform
origin: implementation
tags: [gpui-rewrite]
---
# Show emoji on Linux, where GPUI draws no COLRv1 glyphs

Found on 2026-11-27 while giving the Linux screenshot harness emoji. With Fedora's default emoji font, GPUI draws every emoji as empty space, so a stock Fedora desktop would show no emoji. Fedora's `google-noto-color-emoji-fonts` ships only `Noto-COLRv1.ttf`, a font with a version 1 `COLR` table and no bitmaps, and GPUI 0.3.0 rasterises only `COLR` version 0 layers and `CBDT` or `sbix` bitmaps (zed-industries/zed#42255, open). No fix exists without patching GPUI.

The app ships the bitmap (`CBDT`) Noto Color Emoji under its own family name "Torchsnap Emoji" (`assets/fonts/TorchsnapEmoji.ttf`, ADR 85, `ff74361bb`) and names it in `font_fallbacks` on Linux. The Linux bundle carries the file and the OFL text (`744b6d2ba`, ADR 90). In the GNOME VM at scale 1 (2026-12-11) the running app drew 😀 🎉 👍🏽 🇩🇪 in colour, with Fedora's COLRv1 font installed: in the emoji picker and pasted into the launcher's search field. What is left is the same check at scale 2.

## Decisions

- 2026-12-10, Jakob: the first Linux release ships the bitmap Noto Color Emoji as a fallback.
- 2026-12-11, Jakob (asqr): the font is a resource file next to the mascots, found through the resource lookup (ADR 78) and registered at start on Linux only. A missing file means no emoji and one log line.
- The family has its own name because in the GNOME VM (2026-12-10) the same font under the name "Noto Color Emoji" lost against the system's COLRv1 face of that name.

## Remaining

- Run the app in the GNOME VM at scale 2 with Fedora's COLRv1 font still installed and check that 😀 🎉 👍🏽 🇩🇪 draw in colour and sharp.

## Limit

A grapheme whose first character the UI font covers stays text, such as ❤️ (U+2764 U+FE0F), ★ and ©, since GPUI does not read the variation selector. Changing that needs GPUI.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
