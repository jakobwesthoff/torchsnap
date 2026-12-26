---
title: "Draw small pictures shown large without a dark rim at their edges"
kind: bug
component: ui
horizon: someday
origin: review
tags: [rendering, gpui-rewrite]
---
# Draw small pictures shown large without a dark rim at their edges

A picture whose source is much smaller than the box it is drawn in gets a dark rim along some of its edges. GPUI scales it up on the GPU, and at the edge of its tile in the image atlas the linear filter blends in the neighbouring texels, which are empty (black) or another picture. The rim is half a source pixel wide at the drawn scale. Pictures that are decoded at about their box size, which is what the app does for real clipboard and gadget pictures, show no rim. Parked by Jakob until it becomes a real problem for us; the findings and options below are kept so the decision can be made then.

## Where it shows

The launcher scene `launcher-view-list-with-detail-image` (both themes) draws a 64x48 gradient test image (`gradient_png()`, `ViewScene::ListWithDetailImage` in `crates/torchsnap-app/src/windows/launcher/screenshots.rs`) about 11.7 times larger in the detail pane. Its right edge fades over about 6 px (x=1450 to 1455 of the 1456 px reference), and the left and bottom edges darken slightly. Found in the picture review of the macOS references on 2026-12-01; Linux shows the same.

Real sources that would show it: any raster smaller than its box, for example a 64 px favicon or icon drawn large in a detail pane.

## Cause (confirmed 2026-12-02 by a probe)

- The app does not scale up: `decode_box` in `crates/torchsnap-ui/src/image.rs` decodes with `Scaling::DownOnly`, so a small source reaches GPUI at its own size and GPUI's `img()` magnifies it.
- In the GPUI of the probe (rev faf8f0b, `gpui_wgpu`) atlas tiles have no padding and the sampler filters linearly, so a sample at the tile edge mixes with the texels next to the tile. Read again in Zed `2ef6b6b4` (2026-12-04) and in `gpui_renderer_wgpu` 0.3.0, the version the app uses (2026-12-26): the atlas was reworked (`wgpu_atlas.rs` gives a tile larger than 512 pixels on a side a texture of its own, where every edge is a texture border), but `padding` is still 0 for the packed tiles, the sampler is still linear and the shader (`shaders.wgsl`, the tile uv) does not clamp to the tile. Small pictures, the ones that show the rim, are still packed. Read in the source, not run again.
- Probe, Linux, 2x device scale, in a throwaway story: a solid 16x12 picture drawn at 12x has a band about 12 device pixels wide (half a source texel) on its right and bottom edges; the last pixel is (145,167,186) in light and (36,58,77) in dark against an interior of (90,170,240), so it fades toward black, not toward the background. The same picture scaled on the CPU to the drawn size first, and a 768x576 picture decoded through `decode_box` to the box, are exact up to the last pixel on all four edges.
- Which edges show it depends on where the tile sits in the atlas: edges at the texture border are clamped and stay clean (the first tile's left and top edges), every other edge can bleed. A second small picture placed beside the first bled on its left edge with the first tile's colour.
- Not checked: Metal on macOS (presumably the same, as the atlas layout is GPUI's), and a gradient fixture.

## Options

1. **Scale up in our own decoder.** `decode_box` scales rasters smaller than the box up to the box on the CPU, so GPUI never magnifies. We own the code and the change is small; it changes the decode rule (today "only scale down"), costs memory for the larger bitmap, and turns the rim into a soft but clean edge. Needs tests for the new rule and a line in the ADR or docs that describe the decode policy.
2. **Fix it in GPUI.** Pad atlas tiles by a texel (or clamp sampling to the tile). The clean fix for every GPUI user; needs a fork or an upstream change and a new GPUI release.
3. **Only change the test fixture** to a picture large enough not to be magnified. The reference becomes clean, the behaviour stays hidden for real small sources.

Agent's recommendation on 2026-12-02 was 3 now and 2 later; the lead's was 1 now and an upstream report later, as 3 alone hides a real behaviour.

## Evidence

- [R01, light, cut at the right edge of the image](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-small-pictures-shown-large-without-a-dark-rim-at-their-edges/R01.png) and [the whole picture](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-small-pictures-shown-large-without-a-dark-rim-at-their-edges/R01-full.png) (`launcher-view-list-with-detail-image-light.png`).
- [R02, dark](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-small-pictures-shown-large-without-a-dark-rim-at-their-edges/R02.png) and [the whole picture](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-small-pictures-shown-large-without-a-dark-rim-at-their-edges/R02-full.png) (`launcher-view-list-with-detail-image-dark.png`).
- Probe crops at 4x, dark: [small picture magnified](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-small-pictures-shown-large-without-a-dark-rim-at-their-edges/P01-small-magnified-dark.png), [the same pre-scaled on the CPU](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-small-pictures-shown-large-without-a-dark-rim-at-their-edges/P02-prescaled-dark.png), [a picture at real size](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-small-pictures-shown-large-without-a-dark-rim-at-their-edges/P03-real-size-dark.png), [a second tile's left edge](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-small-pictures-shown-large-without-a-dark-rim-at-their-edges/P04-second-tile-left-dark.png).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it.
- 2026-12-02, Jakob, asqr round 144: later; keep the findings, explanations and options, and decide what to do when it becomes a real problem.

## Revisit when

A real picture in the app (a favicon, an icon or a gadget picture shown in a detail pane) shows the rim, or a GPUI release after 0.3.0 changes the atlas (0.3.0 has no fix for this).
