---
title: "Draw one title bar for the auxiliary windows on every platform"
kind: feature
component: ui
origin: implementation
tags: [linux, ux]
---
# Draw one title bar for the auxiliary windows on every platform

Seen in the GNOME test VM on 2026-12-10: the settings, welcome and console windows open without a title bar, border or shadow, so they cannot be moved, resized or closed with the mouse. GNOME's compositor Mutter does not offer the Wayland protocol `xdg-decoration`, through which a window asks the compositor to draw its frame. On GNOME every Wayland window draws its own frame: GTK and libadwaita apps through the toolkit, Qt apps through a Qt plugin, Firefox, Chromium, Electron apps and Zed on their own. KDE Plasma offers the protocol and draws the frame itself.

## Proposal

GPUI 0.3.0 asks for server-side decorations when the compositor offers `xdg-decoration` and falls back to client-side ones (`gpui_platform_linux` `wayland/window.rs`, `handle_toplevel_decoration_event`). It gives the app what it needs to draw them: `WindowOptions::window_decorations`, `Window::window_decorations` (whether the window has to draw its own), `start_window_move`, `start_window_resize`, `window_controls`, `show_window_menu` and `set_client_inset` for the shadow and resize border (`gpui-0.3.0/src/window.rs`). Zed draws its title bar this way.

- One title bar component in `crates/torchsnap-ui` for the settings, welcome, console and update windows on every platform: the title, drag to move (`start_window_move`, which works on Wayland, X11 and macOS; `window_control_area(Drag)` does nothing on macOS and Linux), double click to zoom, right click for the window menu on Linux. A close button goes through `registry::close`, so the welcome rule (`may_close`) holds.
- On macOS the native traffic lights stay and sit in the bar, as Settings and Welcome already do with `appears_transparent` and `traffic_light_position`. On Linux and later Windows the bar draws close, minimize and maximize itself, in the order `App::button_layout()` reports and as `window_controls()` allows.
- On Linux the windows ask for client-side decorations on every compositor, KDE included (GPUI calls `xdg-decoration`'s `set_mode` when the protocol exists). Check in a KDE VM first.
- A resize border and a shadow through `set_client_inset`, Linux only, for all four windows (all are resizable), with no inset, radius or shadow on tiled edges.
- The welcome window, which cannot be closed before it finished, gets no close button on Linux.
- The docs screenshot tool (`crates/torchsnap-app/src/test_support/docs_window.rs`) supplies measured sizes and colours (32 pt bar, 17 pt corner radius, 14 pt buttons, 13 pt title) and loses its drawn title bar once the app draws one.
- An ADR records the move away from the system title bar; it amends ADR 0002.

## Decisions

- 2026-12-10, Jakob: one bar everywhere with the native traffic lights on macOS and drawn buttons elsewhere (not drawn lights on macOS, not a frame only where the system draws none).
- 2026-12-10, Jakob: Torchsnap's own look, not libadwaita.
- 2026-12-10, Jakob: client-side decorations on KDE too.
- 2026-12-10, Jakob: Console and Update get the transparent bar on macOS as well; their macOS references are checked on the Mac.
- 2026-12-10, Jakob: before implementing, he reviews how the bar is structured so it does not split into many code paths.
- 2026-12-10, Jakob, after the overview (design: one `WindowChrome` in `torchsnap-ui` that asks GPUI's `window.window_decorations()` per window whether the system or the app draws the buttons; `TitleBar`, `WindowButtons`, `ClientFrame`; one `auxiliary_options` in the app): agreed. Title centred; Settings keeps no title. Drawn window buttons are no tab stops, recorded as an exception in the ADR. macOS keeps AppKit's drag and double click.
- 2026-12-10, Jakob: the drawn buttons are our `Button::icon` with the heroicons `x-mark`, `minus`, `arrows-pointing-out` and `arrows-pointing-in`, placed by the desktop's `button-layout` (GPUI `App::button_layout()`), live when it changes. The look is Torchsnap's, the placement the system's.
- 2026-12-10, Jakob: the Settings page keeps the same top strip free as the sidebar, so a drawn button on either side never sits over content; check that the macOS references do not change.
- 2026-12-10, Jakob, after a mockup of six variants: the buttons have no background at rest and a grey icon (neutral step 11). On hover they take the accent's step 4 behind an icon in its step 11, the same tone as the sidebar's selection, in light and dark. Neither GNOME's filled grey circles nor traffic lights on Linux.
- The registry registers `on_window_should_close` with `may_close`; today nothing does, so on Wayland Alt+F4 or the window menu would close an unfinished Welcome.
- 2026-12-10, Jakob: the launcher needs nothing from this todo. It has no title bar, draws its card, corners and shadow into its transparent window, and GNOME draws nothing for a window that decorates itself ("Make the launcher display work on Linux").

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
