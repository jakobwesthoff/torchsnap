---
title: "Render emoji in the Linux screenshot harness"
kind: chore
component: ui
status: blocked
origin: implementation
tags: [linux, testing]
---
# Render emoji in the Linux screenshot harness

The screenshot harness runs on Linux since 2026-11-27: `CosmicTextSystem`
without system fonts and GPUI's `WgpuHeadlessRenderer` over Vulkan, with
Linux references in the `linux` subdirectory of each references
directory. The text system knows only the fonts the harness registers, so
emoji have no glyph: four Linux references show "NO GLYPH" boxes where
macOS shows Apple Color Emoji: `item-grid-emoji-with-caption-light` and
`-dark` (torchsnap-ui), `launcher-view-grid-light` and `-dark`
(torchsnap-app).

## Tried on 2026-11-27

`google-noto-color-emoji-fonts` is installed on mother, and its only file
is `/usr/share/fonts/google-noto-color-emoji-fonts/Noto-COLRv1.ttf`.
Registered in `text_system` with `PlatformTextSystem::add_fonts`, it loads,
but the headless renderer draws its COLRv1 glyphs as nothing: the "NO
GLYPH" boxes became empty space, in ten Linux references rather than four
(`list-icon-kinds`, `list-row-double-height`, `list-row-selected`,
`placeholder-cells`, `placeholder-rows` of torchsnap-ui hold emoji too).
The change was not kept. Fedora's other emoji packages are
`google-noto-emoji-fonts` (monochrome outlines) and
`google-noto-emoji-vf-fonts`; neither is colour. A colour font the renderer
draws would be a bitmap font (CBDT, the upstream `NotoColorEmoji.ttf`),
which Fedora does not package.

## Scope

- Choose the font: a CBDT colour font fetched from upstream, kept outside
  the repository or in it under its licence, or the monochrome
  `google-noto-emoji-fonts`, which shows the shape of each emoji without
  colour.
- In `crates/torchsnap-ui/src/test_support/screenshot.rs`, `text_system`,
  register exactly that font file next to the embedded fonts on Linux, so
  the renderings still depend on no other installed font. Fail with a
  clear message when the file is missing.
- Run `just test-visual-update` and check the references that hold
  emoji.

## Done when

- The Linux references that hold emoji show them, and `just test-visual` passes.

## Relations

- Blocked by: Jakob's choice of the emoji font (colour bitmap from upstream, or Fedora's monochrome one)
- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Relates to: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md)
