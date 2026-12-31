# 82. Let a window show something before it fades out

Date: 2026-12-27

## Status

Accepted

Amends [2. Open windows through a registry that presents, fades and closes them by kind](0002-open-windows-through-a-registry-that-presents-fades-and-closes-them-by-kind.md)

Amends [78. Let it snow in the launcher as an ornament of its own](0078-let-it-snow-in-the-launcher-as-an-ornament-of-its-own.md)

Amended by [98. Close the launcher at once under full snow unless the user asks for the slide](0098-close-the-launcher-at-once-under-full-snow-unless-the-user-asks-for-the-slide.md): the switch for the slide is off by default.

## Context

Full snow slid off at the next opening (ADR 78). It shall slide off when the
launcher closes, before the fade-out. Closing had no place for that: a window
faded out as soon as it began to close.

## Decision

A window says itself what it still shows. `WindowSpec::before_fade_out` runs
when the window starts to close and returns how long the fade-out waits. By
default it does not wait. The launcher lets its snow slide off there, in 0.6
seconds.

`fade::close_faded` keeps the one order of a close: the window takes no input
from then on, shows what it still has to show, fades out and is removed. To
hand keyboard and mouse to the app below meanwhile would belong there too.
That is not built.

Only a close that fades asks the window. A forced close, a quit and a close
under Reduce Motion remove it at once. Opening the window again meanwhile
removes it at once as well.

The next opening after full snow starts anew, whether the snow slid off or
not. A switch in Settings under Appearance, on by default, turns the slide
off.

## Consequences

- With full snow the launcher stays on screen for 0.7 seconds after it was
  dismissed instead of 0.1. The system sends it keys, and clicks on its area,
  until it is gone, and it drops them.
- On Wayland a visible window cannot give the keyboard back, so handing it on
  there would take another kind of window.
- Closing the launcher through the control channel's `window.close` shows no
  slide, as it does not fade either.
