---
title: "Keep the fill of a rounded div with a border inside the border at the corners"
kind: bug
component: ui
impact: low
origin: implementation
tags: [rendering, gpui-rewrite]
---
# Keep the fill of a rounded div with a border inside the border at the corners

A `div` with a background fill, a light border and a corner radius shows a thin fringe of its fill outside the border at each rounded corner. Clearest in the renderer story `primitives-scales-and-fills-light` (`crates/torchsnap-ui`), the accent box: orange pixels outside the light grey border at all four corners. Seen first on Linux (2026-11-29); the macOS reference recorded on 2026-12-01 (`4ed0a8e5`) shows the same fringe, checked enlarged side by side on 2026-12-01. So the cause is not the Linux renderer but the quad drawing both platforms share in GPUI, or how the kit hands the fill and the border to it.

## To find out

- Whether GPUI draws the background quad to the outer edge with the full radius and the border on top with antialiasing, so the fill's antialiased edge peeks out past the border's. Read GPUI's quad shaders in the crates.io sources of the version `Cargo.lock` names (`quad_fragment` in `gpui_platform_apple`, `src/shaders.metal`; `fs_quad` in `gpui_renderer_wgpu`, `src/shaders.wgsl`).
- Whether the kit can avoid it without patching GPUI, for example by insetting the fill by the border width with an inner radius of `radius - border`, and what that costs in elements per box.
- Whether it shows in the real windows (settings sections, cards, selected rows with a border), not only in the story.

## Found since (2026-12-01)

- Cause, from reading GPUI (rev `faf8f0b`, `gpui/src/style.rs` around lines 722-757, inferred, not run): a div's fill and its border are two separate quads with the children between them; both antialias the same outer curve, so the fill's partial coverage shows past the border's. A fix in GPUI is one quad for fill and border (`Style::paint`, about 15-30 lines, a fork); on our side it means insetting the fill by the border width with an inner radius of `radius - border`, or painting boxes ourselves (about 100-200 lines). 
- A further place it shows: since ADR 0054 the renderer rounds the first and last child of a rounded box, so a selected row at a group's corner (fill plus its 2 pt accent bar as a border) now has rounded corners with a fill and a border, and the probe pictures show a faint lighter seam between the group's border and the bar there.
- Still there after the GPUI update to Zed `2ef6b6b4` (2026-12-04): `Style::paint` in `gpui/src/style.rs` is unchanged between `faf8f0b6` and `2ef6b6b4` and still paints fill and border as two quads. The update split the scene's quads for the depth buffer (`Window::insert_quad` in `window.rs`, Zed `be07e43ea0`), which does not change that. The reference `primitives-scales-and-fills-light` (Linux) is byte-identical to before the update, and its accent box has the orange fringe outside the grey border at the top left corner (checked in the pixels: tinted values such as (234, 200, 180) and (231, 203, 185) lie on the outer curve at x 217 to 219, y 97 to 99, against the surface (252, 252, 252) and the border (224, 224, 224)).
- Jakob, asqr round 125 (2026-12-01): keep this todo separate and for later.

## Evidence

- [The enlarged corners, Mac above, Linux below](_assets/01M8RM6Y6VDWATEB92MB87QGAR-keep-the-fill-of-a-rounded-div-with-a-border-inside-the-border-at-the/corners-mac-linux.png), cut from the accent box of both references at six times their size.
