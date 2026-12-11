---
title: "Centre the launcher on GNOME 42 under Wayland"
kind: bug
component: platform
origin: implementation
tags: [linux, ux]
---
# Centre the launcher on GNOME 42 under Wayland

On Ubuntu 22.04.5 (GNOME Shell 42.9, Wayland) the launcher card opens at the upper left of the screen (about x 183 to 865, y 258 to 320 on a 1920x1080 display), not centred. Seen on 2026-12-11 in a VM with both the tarball install and the AppImage of the first Linux packaging. On Fedora 45 (GNOME Shell 51, Wayland) the same build opens the card centred.

## Problem

On Wayland the launcher is a dialog without a parent, and the app cannot place it: `DialogOverlay` in `crates/torchsnap-platform/src/linux/overlay.rs` relies on Mutter centring such a dialog on the monitor. That was tried with GNOME Shell 51 only. Mutter 42 apparently places it differently. Why is not known yet: the placement rule of Mutter 42 for parentless dialogs, the window type or hints GPUI sets, or a setting such as `org.gnome.mutter center-new-windows` are all candidates, none checked. `TOP_BAR_HEIGHT` in the same file is also measured on GNOME Shell 51 only.

## Impact

Users of Ubuntu 22.04 LTS, which the install docs name as a supported system (glibc 2.35), see the launcher in a corner.

## Done when

The cause is known, the launcher opens centred on GNOME 42 and still on current GNOME, and the docs comment in `overlay.rs` states which GNOME versions the placement was tried on.
