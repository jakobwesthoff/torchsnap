---
title: "Bring back the hover emblem at the Settings version line and redesign its links"
kind: improvement
component: ui
status: needs-discussion
origin: request
tags: [gpui-rewrite, ux]
---
# Bring back the hover emblem at the Settings version line and redesign its links

Jakob reported it on 2026-11-17 in his checks of the release bundle built from gpui-rewrite (asqr 01M7MNTJ8E9CCWDS36KMPTW609, answered 13:22). The Settings window's General page lost the emblem at the version number that moved on hover in the Tauri build, and the link buttons there now (torchsnap.app and Acknowledgements, `crates/torchsnap-app/src/windows/settings/pages/general.rs`, the emblem and build line around lines 55 and 214, the Acknowledgements link around 222 to 233 and 412) "dont look nice and kind of out of place there".

## What existed

The Tauri build's `SnappyEmblem` (`src/components/SnappyEmblem.tsx` on `main`, around lines 137 to 148) lifted the emblem on hover (`translate-y` by `--emblem-lift`, 180 ms, `cubic-bezier(0.34, 1.56, 0.64, 1)`, only with motion allowed), with the emblem or a wider parent as the hover group.

## Jakob's proposal

Put the moving emblem back. Then either:
1. On hover over the emblem, properly designed choice buttons appear that lead to the homepage and to the acknowledgements; or
2. the emblem itself links to the homepage, and the acknowledgements get a proper place elsewhere.

## Open

Which of the two, and the look of the buttons: a design question for Jakob, best shown as two or three rendered variants. The lift honours Reduce Motion (see the todo about Reduce Motion not taking effect). GPUI at the pin has transforms only on `Svg` (logbook findings.md, 2026-11-17), so the lift needs either an SVG emblem or an offset in layout.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
