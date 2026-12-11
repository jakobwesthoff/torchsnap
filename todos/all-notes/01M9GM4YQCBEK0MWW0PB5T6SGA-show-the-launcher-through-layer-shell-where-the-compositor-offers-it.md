---
title: "Show the launcher through layer-shell where the compositor offers it"
kind: improvement
component: platform
status: needs-discussion
horizon: someday
origin: discussion
tags: [linux]
---
# Show the launcher through layer-shell where the compositor offers it

On GNOME the Linux launcher is a plain Wayland window: GNOME chooses its position, it shows in Alt-Tab and it probably stays below a full-screen app ("Make the launcher display work on Linux"). Compositors that offer the Wayland protocol `wlr-layer-shell` can do what the macOS panel does. Decided in the launcher round of 2026-12-10 to come after the first Linux test build.

## What layer-shell gives

GPUI 0.3.0 has `WindowKind::LayerShell(LayerShellOptions)` under its `wayland` feature (`gpui-0.3.0/src/platform/layer_shell.rs`, `gpui_platform_linux-0.3.0` `wayland/window.rs`), read in the source on 2026-12-10:

- `layer: Overlay` puts the window above every other, full-screen windows included.
- `anchor` and `margin` place it, so the app decides the position again. Margins are absolute pixels, so the quarter-height rule of ADR 0011 needs the output size from `displays()`.
- `keyboard_interactivity` (`Exclusive` or `OnDemand`) gives it the focus without an activation token.
- `display_id` selects the output. GPUI has no cursor query on Wayland, so "the monitor under the cursor" is not available; with no `display_id` the compositor picks one (not checked which).
- No Alt-Tab or taskbar entry.

Without the protocol, window creation fails with `LayerShellNotSupportedError`, so the app can try it and fall back to the plain window.

Which compositors offer it, from the table at <https://wayland.app/protocols/wlr-layer-shell-unstable-v1> (2026-12-10): KWin (KDE Plasma), COSMIC, Hyprland, niri, Sway, labwc, Wayfire, river and others. Mutter (GNOME) does not.

## Before building

- 2026-12-10, Jakob: discuss the architecture first, so the second window path does not make the launcher's window code complex or unclean: where the choice between layer-shell and the plain window lives, and how placement differs between the two.

## Revisit when

After the first Linux test build, together with the KDE Plasma test.

## Relations

- Depends on: [Check the launcher on two displays and in Alt-Tab on GNOME](01KMH12N6QN7N3MTE2ABQP9ZQ9-check-the-launcher-on-two-displays-and-in-alt-tab-on-gnome.md)
