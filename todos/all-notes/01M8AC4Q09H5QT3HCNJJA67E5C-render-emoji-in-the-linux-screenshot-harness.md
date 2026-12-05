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

## Scope

- Install `google-noto-color-emoji-fonts` on mother (Fedora package,
  OFL-1.1 and Apache-2.0). Installing it was refused to the lead in the
  night of 2026-11-27, so Jakob installs it.
- In `crates/torchsnap-ui/src/test_support/screenshot.rs`, `text_system`,
  register exactly that font file next to the embedded fonts on Linux, so
  the renderings still depend on no other installed font. Fail with a
  clear message when the file is missing.
- Run `just test-visual-update` and check the four references.

## Done when

- The four Linux references show emoji, and `just test-visual` passes.

## Relations

- Blocked by: `google-noto-color-emoji-fonts` installed on mother
- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Relates to: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md)
