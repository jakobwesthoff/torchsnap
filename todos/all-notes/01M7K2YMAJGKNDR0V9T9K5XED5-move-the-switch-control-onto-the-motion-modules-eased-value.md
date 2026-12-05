---
title: "Move the switch control onto the motion module's eased value"
kind: refactor
component: ui
horizon: someday
origin: implementation
tags: [gpui-rewrite]
---
# Move the switch control onto the motion module's eased value

`crates/torchsnap-ui/src/controls/switch.rs` has a private `Slide` (from, to, start instant, cubic ease-out, retarget from the current value, Reduce motion jump). `crates/torchsnap-ui/src/motion/mod.rs` has `Tween`, the same idea as a reusable type (written for the launcher fade, ADR 0097). The two are separate copies of one state machine.

## Suggested change

Build the switch's thumb on `Tween` and delete `Slide`, keeping its tests as the check that the behaviour is unchanged. Differences to settle: `Slide` reads `std::time::Instant::now()` where `Tween` takes the clock as an argument (the fade uses the executor's clock), and `Slide` derives its end from `checked` on every render while `Tween` is retargeted explicitly.

## Revisit when

No trigger known; reconsider at the next sweep.
