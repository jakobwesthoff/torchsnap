---
title: "Keep the launcher out of the taskbar on Linux"
kind: investigation
component: platform
horizon: someday
origin: discussion
tags: [linux, ux]
---
# Keep the launcher out of the taskbar on Linux

While the launcher is open, KDE Plasma (Wayland) and XFCE (X11) show it
as a button in the taskbar, titled "Torchsnap". Seen in the VM checks of
2026-12-11; on KDE the button also has a generic icon because the window
names no app id. The launcher is a short-lived overlay, so the entry adds
nothing and comes and goes each time the launcher opens. Jakob asked on
2026-12-11 to find out later whether Torchsnap can prevent it.

## Context

- The launcher opens as a GPUI `WindowKind::Dialog` without a parent:
  `DialogOverlay` on Wayland (`crates/torchsnap-platform/src/linux/overlay.rs`,
  ADR 0083) and `X11Overlay` on X11
  (`crates/torchsnap-platform/src/linux/x11_overlay.rs`, ADR 0088). On
  X11, gpui_linux sets `_NET_WM_WINDOW_TYPE_DIALOG` for it
  (`gpui_linux/src/linux/x11/window.rs`), and the window managers tried
  give such a dialog a taskbar entry. The VM checks of ADR 0088 still saw
  the entry with client decorations.
- Not checked on GNOME: GNOME has no taskbar by default, but the dash
  and the overview may still list the window.

## Options

- **X11:** set `_NET_WM_STATE_SKIP_TASKBAR` (and `_SKIP_PAGER`) on the
  launcher window, through x11rb on the raw window id, in
  `X11Overlay::place`. GPUI exposes no setting for it.
- **Wayland:** xdg-shell has no skip-taskbar hint. A layer-shell surface
  has no taskbar entry, so the layer-shell route (see Relations) would
  remove it on compositors that offer layer-shell. Whether KDE offers a
  way for a plain xdg-shell window is unexplored.

## Open questions

- Does GNOME list the launcher in the dash or the overview? Alt-Tab
  never shows it, because the launcher closes on focus loss.
- Is the X11 hint enough on xfwm4 and KWin on X11, and does it affect
  focus or placement?

## Revisit when

The layer-shell todo is picked up, or a user reports the taskbar entry.

## Relations

- Relates to: [Show the launcher through layer-shell where the compositor offers it](01M9GM4YQCBEK0MWW0PB5T6SGA-show-the-launcher-through-layer-shell-where-the-compositor-offers-it.md), removes the entry on Wayland
- Relates to: [Check the launcher on two displays and in Alt-Tab on GNOME](01KMH12N6QN7N3MTE2ABQP9ZQ9-check-the-launcher-on-two-displays-and-in-alt-tab-on-gnome.md)
