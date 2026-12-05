---
title: "Say in the motion module why transitions run on Tween and not on GPUI's with_spring"
kind: docs
component: ui
impact: low
origin: discussion
tags: [gpui-rewrite]
---
# Say in the motion module why transitions run on Tween and not on GPUI's with_spring

Found on 2026-11-24 while walking through the settings emblem in a GPUI
learning session. GPUI at the pin (zed `faf8f0b6`) has a building block
for exactly the emblem's lift and the switch's knob, and
`crates/torchsnap-ui/src/motion/mod.rs` does not say why the rewrite
uses its own `Tween` instead. A reader who knows GPUI expects the
built-in and has to reconstruct the reason.

## What GPUI offers

`AnimationExt::with_spring` (`crates/gpui/src/elements/animation.rs`,
around lines 118-155) keeps a spring's position and velocity in element
state under an id. A new target turns it from where it is, without a
jump, it requests its own animation frames, and under
`cx.reduce_motion()` it jumps to the target. A `bool` target yields an
`AnimationPhase` from 0 to 1 that may overshoot. A probe on 2026-11-24
confirmed all three: with `SpringConfig::new(1568.0, 48.2, 1.0)` a lift
of 10 px overshoots by about 1 px around 80 ms and settles, a flip
midway turns back from the current position, and after
`cx.set_reduce_motion(true)` the element is at its target at once.

## Why `Tween` fits better here

Read in the code on 2026-11-24:

- `with_spring` and a one-shot `with_animation` read the wall clock
  (`Instant::now()`, `animation.rs` lines 271, 403 and 434). The test
  executor's `advance_clock` does not move them. `Tween` is sampled at
  `cx.background_executor().now()` (`EmblemLink::rise_now`,
  `controls/switch.rs` around line 98, `motion/window.rs` around line
  53), which tests advance: the emblem tests check the overshoot, the
  settle and the start at the first frame that way (`settle` in
  `windows/settings/pages/emblem/tests.rs`).
- `Tween` follows the Tauri build's CSS curves exactly
  (`Curve::CubicBezier`); a spring only comes close to them.

## Suggested change

Add a paragraph to the module doc of `motion/mod.rs` that names
`with_spring` and `with_animation`, says that they read the wall clock
that tests cannot advance, and that `Tween` keeps the CSS curves.

## When the emblem and the switch could move to with_spring

GPUI's animation elements read the executor's clock, or the CSS curves
stop mattering. Then moving the emblem lift and the switch to
`with_spring` removes the per-view tween plumbing.

## Relations

- Relates to: [Forward Reduce Motion to GPUI's App::set_reduce_motion](01M7WMMY7TRJEE7KH28QT02AF7-forward-reduce-motion-to-gpuis-app-set-reduce-motion.md)
