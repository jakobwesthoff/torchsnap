---
title: "Show the launcher through layer-shell where the compositor offers it"
kind: improvement
component: platform
status: needs-discussion
origin: discussion
tags: [linux]
---
# Show the launcher through layer-shell where the compositor offers it

On GNOME the Linux launcher is a plain Wayland window: GNOME chooses its position and it probably stays below a full-screen app. Whether it shows in Alt-Tab is not checked (see Relations). Compositors that offer the Wayland protocol `wlr-layer-shell` can do what the macOS panel does. Decided in the launcher round of 2026-12-10 to come after the first Linux test build. That build and the checks in a KDE Plasma VM (2026-12-11) are done, so the discussion below is next.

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

## Ideas and questions to discuss

Collected on 2026-12-30. None of them is decided or tried.

- Choosing the window: the app could try layer-shell first on every Wayland session, and on `LayerShellNotSupportedError` remember the answer for the rest of the run and open the window again as today's `Dialog`. That needs no list of desktops. The alternative is to ask for the protocol once at start, as `LinuxSession` does for other services. Which of the two fits ADR 0068 better?
- Fallback: should it stay the `Dialog` of `DialogOverlay`? Mutter centres it from version 47 on, so nothing would change on GNOME.
- Tiling compositors: does Sway or Hyprland give today's `Dialog` a tile, or let it float? If it gets a tile, layer-shell matters more there than on KDE Plasma.
- Placement: without an anchor the compositor centres the surface. An anchor to the top or bottom edge with a margin gives a fixed height. Which one matches the quarter-height rule of ADR 0011, and how do the panels' reserved strips change the result?
- Focus: with `Exclusive` keyboard interactivity, does the launcher still notice a click outside and hide? If not, is `OnDemand` enough to get the focus on opening?

## Relations

- Depends on: [Check the launcher in Alt-Tab on GNOME](01KMH12N6QN7N3MTE2ABQP9ZQ9-check-the-launcher-in-alt-tab-on-gnome.md)
