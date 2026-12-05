---
title: "Keep the fill of a rounded div with a border inside the border at the corners"
kind: bug
component: ui
impact: low
origin: implementation
tags: [rendering, gpui-rewrite]
---
# Keep the fill of a rounded div with a border inside the border at the corners

A `div` with a background fill, a light border and a corner radius shows a thin fringe of its fill outside the border at each rounded corner. Clearest in the renderer story `primitives-scales-and-fills-light` (`crates/torchsnap-ui`), the accent box: orange pixels outside the light grey border at all four corners. Seen first on Linux (2026-11-29); the macOS reference recorded on 2026-12-01 (`dbaffb94`) shows the same fringe, checked enlarged side by side on 2026-12-01. So the cause is not the Linux renderer but the quad drawing both platforms share in GPUI, or how the kit hands the fill and the border to it.

## To find out

- Whether GPUI draws the background quad to the outer edge with the full radius and the border on top with antialiasing, so the fill's antialiased edge peeks out past the border's. Read GPUI's quad shader (`crates/gpui` in the Zed checkout, the `quad` fragment code for Metal and for wgpu).
- Whether the kit can avoid it without patching GPUI, for example by insetting the fill by the border width with an inner radius of `radius - border`, and what that costs in elements per box.
- Whether it shows in the real windows (settings sections, cards, selected rows with a border), not only in the story.

## Evidence

- [The enlarged corners, Mac above, Linux below](_assets/01M8RM6Y6VDWATEB92MB87QGAR-keep-the-fill-of-a-rounded-div-with-a-border-inside-the-border-at-the/corners-mac-linux.png), cut from the accent box of both references at six times their size.
