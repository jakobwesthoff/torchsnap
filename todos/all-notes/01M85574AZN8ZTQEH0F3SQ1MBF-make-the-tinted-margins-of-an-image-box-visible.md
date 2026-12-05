---
title: "Make the tinted margins of an image box visible"
kind: improvement
component: ui
origin: request
tags: [gpui-rewrite, ux]
---
# Make the tinted margins of an image box visible

An image in a gadget view stands in a 4:3 box; a picture of another shape is drawn whole and centred, and the free margins get a tint. That tint is barely visible, so a 16:9 picture beside text looks as if the text started above the picture. Jakob, 2026-11-23, looking at the reference `view-card-decoded-light.png`, verbatim: "leg mal nen todo an, das wir hier die \"Tönung\" ändern müssen, die erkennt man quasi nicht". He chose to keep the alignment (picture centred in its box) and change only the tint.

## Where

`crates/torchsnap-app/src/shared/gadget_view/content.rs`, the image box (around line 974): `.when(ready, |image_box| image_box.bg(self.palette.surface_inset))`. `surface_inset` is barely apart from the view's background in light and dark.

## Suggested approach

Pick a tint (or a thin border) that sets the box off in both themes, from the theme tokens rather than a new colour; show light and dark variants to Jakob before the change; re-render the image references (`view-picture-*`, `view-row-*`, `view-card-*`, `view-capped-*`, `launcher-view-split-image-*`).
