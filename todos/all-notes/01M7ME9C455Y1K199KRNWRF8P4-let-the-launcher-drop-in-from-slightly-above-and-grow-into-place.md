---
title: "Let the launcher drop in from slightly above and grow into place"
kind: improvement
component: ui
horizon: someday
origin: request
tags: [gpui-rewrite, ux]
---
# Let the launcher drop in from slightly above and grow into place

Jakob asked on 2026-11-17 whether the launcher could, besides its fade (ADR 0002, `torchsnap-ui::motion`, ~80 ms in, ~100 ms out), move in from a little higher up and start a little smaller than its final size, the "drop in" Spotlight and Raycast use. He wants it kept as a possible future tweak, not built now.

## What is possible

- **Slide from above: cheap and cross-platform.** The motion module's `Tween` can drive a vertical offset of a few points (6 to 8 pt) next to the opacity; the launcher root gets it as a top offset. No platform code, same removal path as the fade (the plan's removal section in the rewrite logbook, `plans/rw-launcherfeel-fade-plan.md`). Estimate: half a day with tests and a probe measurement.
- **Start smaller (scale ~0.96 to 0.98): not cleanly possible at the current GPUI pin.** GPUI has transforms only for SVG elements (`with_transformation` in `crates/gpui/src/elements/svg.rs` at revision faf8f0b6, and still only there at `2ef6b6b4`), not for divs or text (the app already notes "GPUI elements have no transforms" in `shared/launcher_parts/mascot.rs`). The alternatives: a layer transform on the platform side (`CALayer` on macOS; real scaling but macOS-only, against the cross-platform goal of the fade), scaling only the card box (text keeps its size, looks wrong), or element transforms in GPUI upstream (a renderer change).

## Proposal

When this is picked up: add the slide to the existing fade, and add the scale only once GPUI supports element transforms. Respect Reduce motion (no movement) and keep the durations in the motion constants so they stay tunable in one place.

## Revisit when

Jakob wants to tune the launcher's appearance, or GPUI gains transforms for arbitrary elements (check at each GPUI pin raise).

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
