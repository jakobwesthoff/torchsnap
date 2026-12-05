---
title: "A click on the mascot's transparent area does not dismiss the launcher"
kind: bug
component: ui
impact: low
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# A click on the mascot's transparent area does not dismiss the launcher

Jakob reported on 2026-11-16 (GPUI bundle): "clicking on the transparent area of a mascot does not dismiss the launcher". A click beside the card dismisses the launcher, but a click that lands inside the mascot image's square box on a transparent pixel does nothing. He rated it not critical; fix it if it is easy.

## Problem

Read in the code (2026-11-16, gpui-rewrite 849549c0): `LauncherMascot::render` (`crates/torchsnap-app/src/shared/launcher_parts/launcher_mascot.rs`) gives the div that holds the image the full square size (`size(px(placement.size))`) and registers `on_mouse_down(MouseButton::Left, ..)` that always calls `cx.stop_propagation()` (to keep a click on the mascot from reaching the click-outside handler) and opens the info overlay on a double click. The launcher root's handler that dismisses on a click in the transparent area (`windows/launcher/mod.rs`, "A click on the transparent area around the card dismisses", `on_mouse_down` with `session::dismiss`) therefore never sees clicks inside the mascot's box, opaque or not. The card itself stops propagation too (`mod.rs`, "Clicks inside the card never reach the dismiss handler").

## Suggested fix

Hit-test the image: in the mascot's mouse-down handler, map the click position into the decoded frame (the element's bounds recorded at prepaint, the frame size of the `RenderImage`, which is the WebP file size, e.g. 384 px for a 192 pt mascot at 2x; sidekick frames are already mirrored by `mascot::decode`) and read the pixel's alpha (BGRA bytes). Only on a visible pixel (alpha above a small threshold) stop propagation and count the double click; on a transparent pixel do nothing, so the event reaches the card (no dismiss) or the root (dismiss) as if the mascot were not there. Cursor and the info overlay's double click follow the same rule. Tests: a click on an opaque pixel neither dismisses nor reaches the root; a click on a transparent corner of the box outside the card reaches the root handler; a double click on a transparent pixel opens no info overlay.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
