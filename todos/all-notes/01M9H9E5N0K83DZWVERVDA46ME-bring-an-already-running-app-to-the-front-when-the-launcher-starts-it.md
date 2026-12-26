---
title: "Bring an already running app to the front when the launcher starts it on Linux"
kind: improvement
component: platform
origin: discussion
tags: [linux, ux]
---
# Bring an already running app to the front when the launcher starts it on Linux

Agreed while designing app launching on Linux (step 4 of the Linux port,
2026-12-11). When the launcher starts an app that is already running, the
app stays behind the current window on GNOME Wayland instead of coming to
the front. Seen in the GNOME test VM on 2026-12-10: `gio launch` of a
running app did not raise its window. Jakob accepted this for the first
Linux version.

## Goal

A launch from the launcher raises an already running app, as on macOS.

## Proposal

Wayland only raises a window for a request that carries an
`xdg_activation_v1` token derived from the user's last input. GPUI 0.3.0
requests such a token for its own `Window::activate`
(`gpui_platform_linux`, `wayland/window.rs`) but does not hand one out, so
the app cannot pass it on. Two parts:

- GPUI: an API that returns a token for the last input event (a patch or
  an upstream change).
- Torchsnap: the Linux `AppLauncher` sets `XDG_ACTIVATION_TOKEN` (and
  `DESKTOP_STARTUP_ID` for X11) in the environment of `gio launch`, which
  passes it to the app.

## Open questions

- Whether upstream GPUI takes such an API, or Torchsnap carries a patch.
- Whether KDE and other compositors honour the token the same way.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
