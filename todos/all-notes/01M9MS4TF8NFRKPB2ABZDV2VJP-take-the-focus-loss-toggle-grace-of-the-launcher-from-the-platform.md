---
title: "Take the focus-loss toggle grace of the launcher from the platform"
kind: refactor
component: platform
horizon: next
origin: discussion
tags: [linux, ux]
---
# Take the focus-loss toggle grace of the launcher from the platform

`FOCUS_LOSS_TOGGLE_GRACE` in `crates/torchsnap-app/src/windows/launcher/session.rs` is 750 ms on every Linux and zero on macOS, chosen with `cfg!(target_os = "linux")`. It exists for XFCE (commit `377fceb11`, 2026-12-11): the desktop shortcut's key press takes the focus from the open launcher, which hides it, before the toggle command arrives, so the toggle opened it again. Whether GNOME and KDE need it was never measured. Found on 2026-12-12 in the sweep for platform code outside the platform crate.

## Decisions (Jakob, 2026-12-12)

- The platform names the grace: a method `focus_loss_toggle_grace()` on `OverlayWindow`, zero by default. The Linux overlays take the value per desktop from `LinuxSession` when they are built.
- Measure in the VMs on GNOME, KDE and XFCE how long the toggle arrives after the focus loss, and set each desktop's value from that.
