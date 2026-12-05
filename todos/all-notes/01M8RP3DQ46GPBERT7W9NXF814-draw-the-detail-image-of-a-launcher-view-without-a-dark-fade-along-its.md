---
title: "Draw the detail image of a launcher view without a dark fade along its right edge"
kind: improvement
component: ui
origin: review
tags: [rendering, gpui-rewrite]
---
# Draw the detail image of a launcher view without a dark fade along its right edge

In the launcher scene `launcher-view-list-with-detail-image` (both themes), the picture in the detail pane has a dark fade about 6 px wide along its right edge only. The pixels run from the image colour to grey over x=1450 to 1455 of the 1456 px wide reference; the left, top and bottom edges are sharp. Dark theme: the strip fades toward the dark pane colour. Linux shows the same strip (checked by the lead). It looks like a resampling or clip artefact, not something the scene asks for.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crops) and decided in asqr round 106 the same day.

## Problem

The scene draws a 64x48 gradient test image as the only child of the detail pane (`ViewScene::ListWithDetailImage` in `crates/torchsnap-app/src/windows/launcher/screenshots.rs`, around line 995, an `ImageProps` with `ImageSource::Key("photo")`). Nothing in the scene says the edge should fade. The image is drawn by the renderer's image element (`crates/torchsnap-ui/src/image.rs`) and scaled to the pane's width. Not yet known whether the strip comes from the test image itself, from the scaling, or from the clip of the pane. Not reproduced beyond the references.

## To find out

- Whether the 64x48 source already has the strip (open the fixture bytes), or whether it appears only after scaling.
- If it is scaling or clipping, whether the real clipboard and gadget pictures show it too, not only this fixture.

## Evidence

- [R01, light, cut at the right edge of the image](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-the-detail-image-of-a-launcher-view-without-a-dark-fade-along-its/R01.png) and [the whole picture](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-the-detail-image-of-a-launcher-view-without-a-dark-fade-along-its/R01-full.png) (`launcher-view-list-with-detail-image-light.png`).
- [R02, dark](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-the-detail-image-of-a-launcher-view-without-a-dark-fade-along-its/R02.png) and [the whole picture](_assets/01M8RP3DQ46GPBERT7W9NXF814-draw-the-detail-image-of-a-launcher-view-without-a-dark-fade-along-its/R02-full.png) (`launcher-view-list-with-detail-image-dark.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen); no note.
