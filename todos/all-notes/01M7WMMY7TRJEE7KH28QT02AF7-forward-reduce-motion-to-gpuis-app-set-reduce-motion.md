---
title: "Forward Reduce Motion to GPUI's App::set_reduce_motion"
kind: refactor
component: ui
origin: discussion
tags: [accessibility, gpui-rewrite]
---
# Forward Reduce Motion to GPUI's App::set_reduce_motion

Found on 2026-11-20 while comparing the rewrite with GPUI's own best
practice in a GPUI learning session. GPUI has a built-in Reduce Motion
flag, and the rewrite never sets it: the OS setting only reaches
torchsnap's own `Theme::reduce_motion`. Every animation therefore has to
check the theme flag by hand, and an animation that forgets the check
ignores the setting.

## What GPUI offers at the pin (zed `faf8f0b6`)

- `App::reduce_motion()` and `App::set_reduce_motion(bool)`
  (`crates/gpui/src/app.rs:1358-1369`); the setter refreshes all
  windows on a change. GPUI does not read the OS setting itself; the app
  sets the flag. Zed does that from its settings in
  `crates/zed/src/zed.rs` (`init_reduce_motion`).
- `AnimationExt::with_animation` respects the flag on its own
  (`crates/gpui/src/elements/animation.rs:75-80`): a one-shot animation
  renders its end state, a repeating one its start state, and no frames
  are scheduled. Animated images stop too (`elements/img.rs:321, 385`).

## Today in the rewrite

- `crates/torchsnap-app/src/platform.rs`, `apply_reduce_motion`, copies
  the OS value into `Theme::set_reduce_motion`
  (`crates/torchsnap-ui/src/theme/mod.rs`, around line 161), which never calls
  `cx.set_reduce_motion`.
- `ProgressBar` checks `Theme::of(cx).reduce_motion` before its
  `with_animation` pulse (`crates/torchsnap-ui/src/controls/progress_bar.rs`, around line 99).
  Transitions go through `motion::duration` (`crates/torchsnap-ui/src/motion/mod.rs`, around line 89).

Nothing behaves wrong today, as far as a read of the code shows: every
animation found does its own check. `with_animation` has four callers,
each behind a `Theme::of(cx).reduce_motion` branch (read 2026-11-20 on
the base and in step R3's branch, which adds none):
`crates/torchsnap-ui/src/controls/progress_bar.rs`,
`crates/torchsnap-app/src/windows/welcome/mod.rs` (the page fade),
`crates/torchsnap-app/src/shared/launcher_parts/mascot_info_overlay.rs`
and `crates/torchsnap-app/src/windows/settings/page_view.rs`.

## Suggested change

Have `Theme::set_reduce_motion` also call `cx.set_reduce_motion` with
the same value, and cover it in the theme tests (`cx.reduce_motion()`
follows the setting). Keep the explicit `ProgressBar` branch: GPUI's
still state for a repeating animation is its start state, which for the
pulse (`pulsating_between(0.35, 1.0)`) would be a dimmed bar instead of
today's full bar. Mention in `docs/development.md` that
`with_animation` honours the flag on its own.
