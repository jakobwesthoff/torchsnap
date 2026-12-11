---
title: "Centre the launcher on GNOME before 47 under Wayland"
kind: bug
component: platform
status: needs-discussion
horizon: someday
origin: implementation
tags: [linux, ux]
---
# Centre the launcher on GNOME before 47 under Wayland

On GNOME older than 47 under Wayland the launcher opens at the top left of the work area (below the top bar, right of the dock), not centred. Seen on 2026-12-11 on Ubuntu 22.04.5 (GNOME Shell 42.9) with the tarball install, the AppImage and a debug build. Ubuntu 24.04 (Mutter 46) and Debian 12 (GNOME 43) lack the same protocol and behave the same way by the source; not run. GNOME 47 and newer centre it (Fedora 45 with GNOME Shell 51 tried).

## Cause

Confirmed in a VM and in the Mutter source on 2026-12-11:

- GPUI creates `WindowKind::Dialog` as an `xdg_toplevel` and sends `xdg_dialog_v1.set_modal()` only when the compositor offers the `xdg_wm_dialog_v1` global (`gpui_platform_linux` 0.3.0, `src/linux/wayland/window.rs`, around lines 270 to 288).
- Mutter implements that protocol from 47.0 (`src/wayland/meta-wayland-xdg-dialog.c`, "wayland: Implement the XDG dialog protocol", 2024-05-22); `xdg_dialog_set_modal()` makes the window `META_WINDOW_MODAL_DIALOG`.
- `window_place_centered()` in Mutter's `src/core/place.c` centres dialogs, modal dialogs and splash screens, and a normal window only with `center-new-windows`, which is off by default. Without the protocol the launcher stays `META_WINDOW_NORMAL` and the cascade starts at the work area origin.
- In the VM, `WAYLAND_DEBUG` showed no `xdg_wm_dialog_v1` in the registry, and `gsettings set org.gnome.mutter center-new-windows true` made the launcher open centred.

## Decisions

- 2026-12-11, Jakob: document it for now. The `overlay.rs` module comment states the cause, and the Linux page of torchsnap-docs ("Limits on GNOME") names the affected versions and the `center-new-windows` setting. Setting that preference from the app is rejected, as it changes a global user setting.

## Options for later

- XWayland fallback: on a Wayland compositor without `xdg_wm_dialog_v1`, start through X11, where `X11Overlay` places the window itself. Needs the backend chosen before GPUI starts (GPUI's choice decides `LinuxSession.display`), detecting the missing global before a window exists, and renders blurred at fractional scale. A first try with `WAYLAND_DISPLAY` unset showed no launcher; not investigated.
- A transparent window the size of the work area, which the cascade places at the origin, with the card centred inside. Changes the launcher layout (ADR 11 sizes the window to its card) and needs clicks outside the card handled.

## Revisit when

Users of GNOME before 47 report the corner placement, or an LTS distribution with GNOME before 47 becomes a main target.
