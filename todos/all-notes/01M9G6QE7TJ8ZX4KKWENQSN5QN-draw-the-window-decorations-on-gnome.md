---
title: "Draw the window decorations on GNOME"
kind: feature
component: ui
status: needs-discussion
origin: implementation
tags: [linux, ux]
---
# Draw the window decorations on GNOME

Seen in the GNOME test VM on 2026-12-10: the settings, welcome and console windows open without a title bar, border or shadow, so they cannot be moved, resized or closed with the mouse. GNOME's compositor Mutter does not offer the Wayland protocol `xdg-decoration`, through which a window asks the compositor to draw its frame. On GNOME every Wayland window draws its own frame: GTK and libadwaita apps through the toolkit, Qt apps through a Qt plugin, Firefox, Chromium, Electron apps and Zed on their own. KDE Plasma offers the protocol and draws the frame itself.

## Proposal

GPUI 0.3.0 asks for server-side decorations when the compositor offers `xdg-decoration` and falls back to client-side ones (`gpui_platform_linux` `wayland/window.rs`, `handle_toplevel_decoration_event`). It gives the app what it needs to draw them: `WindowOptions::window_decorations`, `Window::window_decorations` (whether the window has to draw its own), `start_window_move`, `start_window_resize`, `window_controls`, `show_window_menu` and `set_client_inset` for the shadow and resize border (`gpui-0.3.0/src/window.rs`). Zed draws its title bar this way.

- A title bar component in `crates/torchsnap-ui` for the settings, welcome, console and update windows, used only when `window_decorations()` says the client draws: the title, a close button (minimize and maximize as `window_controls` reports them), drag to move, double click per the desktop's setting, right click for the window menu.
- A resize border and a shadow through `set_client_inset`, for the windows that can be resized.
- macOS keeps its native title bars (`TitlebarOptions`, ADR 0002). KDE keeps the compositor's frame.
- The welcome window, which cannot be closed before it finished, gets no close button.

## Open questions

- The look: close to libadwaita (GNOME's own apps), or Torchsnap's own style.
- Whether the launcher, which has no title bar on any platform, needs anything on GNOME.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
