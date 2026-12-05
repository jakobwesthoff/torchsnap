---
title: "Move the settings emblem's lift onto GPUI's with_spring"
kind: refactor
component: ui
impact: low
origin: discussion
tags: [gpui-rewrite, testing]
---
# Move the settings emblem's lift onto GPUI's with_spring

Decided by Jakob on 2026-11-24, in a GPUI learning session on the
settings emblem, for later: the emblem's lift on hover and keyboard
focus moves from torchsnap's own `Tween` to GPUI's `with_spring`, the
building block GPUI at the pin (zed `faf8f0b6`) has for this case.

## Today

`EmblemLink` (`crates/torchsnap-app/src/windows/settings/pages/emblem.rs`)
keeps a `rise: Tween` and calls `rise_now` in every `render`: it
retargets the tween to 1 or 0, samples it at
`cx.background_executor().now()` and calls
`window.request_animation_frame()` while it runs. The picture's `top` is
the rest position minus that value times `lift_points()`.

## With the spring

`AnimationExt::with_spring` (`crates/gpui/src/elements/animation.rs`,
around lines 118-155) keeps position and speed in element state under
an id, turns from where it is on a new target, requests its own frames
and jumps to the target under `cx.reduce_motion()`. The `rise` field,
`rise_now` and the `Duration`/`Curve` constants go; the picture gets:

```rust
// Under Reduce motion the owl stays down: a jump is motion too.
let rising = lifted && !Theme::of(cx).reduce_motion;
// ...
.with_spring(
    "general-emblem-rise",
    SpringAnimation::new(if rising { RISE } else { SETTLE }).to(rising),
    move |picture, phase| {
        let rest = px(-y * scale);
        picture.top(phase.interpolate(rest, rest - px(lift_points())))
    },
)
```

with `RISE = SpringConfig::new(1568.0, 48.2, 1.0)` (past the lift by
about a tenth, peaking near 100 ms, close to the Tauri build's
`cubic-bezier(0.34, 1.56, 0.64, 1)` over 180 ms) and
`SETTLE = SpringConfig::new(625.0, 50.0, 1.0)` (no overshoot, within
1 % after 260 ms). This version passed `cargo check -p torchsnap-app
--lib` on 2026-11-24. A probe with the same API: a 10 px lift went
about 1 px past the top near 80 ms and settled, a flip midway turned
back without a jump, and after `cx.set_reduce_motion(true)` the element
was at its target at once.

## What the tests lose

`with_spring` reads the wall clock (`Instant::now()`, `animation.rs`
line 271); the test executor's `advance_clock` does not move it. The
emblem tests that step through the move with `settle`
(`windows/settings/pages/emblem/tests.rs`) have to wait real time and
check end states: the overshoot within the headroom and the start at
the first frame cannot be checked to the millisecond any more. The
geometry test that the owl's ears stay inside `HEADROOM` at the peak
can stay a pure calculation, using the spring's peak instead of the
bezier's.

## Out of scope

The switch knob (`crates/torchsnap-ui/src/controls/switch.rs`) and the
window fade (`crates/torchsnap-ui/src/motion/window.rs`) use `Tween`
too. Whether they follow is decided after the emblem.

## Relations

- Relates to: [Forward Reduce Motion to GPUI's App::set_reduce_motion](01M7WMMY7TRJEE7KH28QT02AF7-forward-reduce-motion-to-gpuis-app-set-reduce-motion.md)
