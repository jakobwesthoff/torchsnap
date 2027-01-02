# 14. Show no animation while the system is set to reduce motion

Date: 2026-03-25

## Status

Accepted

## Context

macOS has the setting Reduce motion for people who do not want things to
move on their screen. Torchsnap uses little motion, but some things do move.
The launcher fades in and out (ADR 171), a switch slides, and snow falls in
the launcher in winter (ADR 170).

## Decision

While the system asks for less motion, nothing in Torchsnap is animated.
Only the cursor in a text field still blinks, as in other programs.

- **A transition takes no time.** Code that moves something from one state
  to another gets its time from `motion::duration`, which returns zero then.
  So the launcher is there at once, without a fade.
- **What repeats stands still.** A symbol that turns while something loads,
  for example, shows without turning. This also holds for the animations of
  gadgets.
- **An ornament is left out.** The snow does not appear at all.

Torchsnap follows the setting while it runs, and a change counts at once. It
also tells GPUI, the UI framework, whose own animations then stand still by
themselves.

## Consequences

- Whoever adds an animation uses `motion::duration` or an animation of GPUI.
  Code that asks for each frame on its own has to check the setting itself.
- On Linux, Torchsnap does not read the setting of the desktop yet, and
  everything moves there
  (`01M9H1M1DHDZVMPCT0XDZSR78A-follow-the-desktops-reduce-motion-setting-on-linux.md`).
