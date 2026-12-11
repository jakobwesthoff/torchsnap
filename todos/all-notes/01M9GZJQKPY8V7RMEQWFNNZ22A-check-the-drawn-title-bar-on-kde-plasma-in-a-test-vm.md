---
title: "Check the drawn title bar on KDE Plasma in a test VM"
kind: chore
component: project
origin: implementation
tags: [linux, testing, ux]
---
# Check the drawn title bar on KDE Plasma in a test VM

The auxiliary windows (Settings, Welcome, Console, Software Update) ask every Linux desktop to let the app draw their frame, KDE Plasma included (ADR 81). The drawn bar was tried only on GNOME, in the test VM of `tools/linux-vm`, which builds no KDE image yet (`planned_desktops="kde xfce"` in `tools/linux-vm/vm`). Filed 2026-12-10 while implementing the drawn title bar.

## Scope

- Add a KDE Plasma desktop to `tools/linux-vm`: a kickstart part `kickstart/desktop-kde.ks` and `kde` in `implemented_desktops`.
- In that VM, check the drawn frame of each auxiliary window as on GNOME: the move by the bar, a double click on it, the window menu on a right click, the resize at every edge and corner, the window buttons in the order of KWin's button layout (System Settings, Window Decorations, Titlebar Buttons), a change of that layout while a window is open, the tiled and maximized frame without margin, corners and shadow, and that the welcome refuses Alt+F4.
- Check the fallback where KWin draws the frame itself (`Chrome::System` in `crates/torchsnap-ui/src/layout/window_chrome/mod.rs`), for example with a KWin window rule that forces the system's title bar. The window then shows KWin's title bar with its title above Torchsnap's titled bar, so the title appears twice. Decide with the maintainer whether that is acceptable or whether the titled bar drops its title under `Chrome::System` on Linux.

## Done when

The KDE image builds with `tools/linux-vm/vm build kde`, every check above passes or has its own todo, and the doubled title is decided.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
