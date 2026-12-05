---
title: "Build the GPUI app on Linux"
kind: feature
component: platform
origin: discussion
tags: [linux, gpui-rewrite]
---
# Build the GPUI app on Linux

Torchsnap builds on macOS only. Linux comes later (decided 2026-11-15, when the app moved from Tauri to GPUI): `crates/torchsnap-platform/src/unsupported/` answers every window, tray, hotkey and login item call with `PlatformError::Unsupported`, and CI (`.github/workflows/ci.yml`) runs `just fullcycle` on macOS only. This todo is the work of getting the app to build, start and show a window on Linux. The launcher display, the tray, the hotkeys and the packaging are separate todos that build on it.

## Scope

- Build `torchsnap-core`, `torchsnap-ui` and `torchsnap-app` on Linux, on X11 and Wayland, with the system packages GPUI's Linux backends need.
- A development recipe that starts the app on Linux, next to the macOS one.
- A written build guide that replaces `docs/Howto-build-on-fedora-43.md`. That howto describes the Tauri build (WebKitGTK, GTK 3, `src-tauri/`), so it is wrong for the GPUI app. It stays with a banner or goes with the guide; the repository docs package of the rewrite decides which.

## Open questions

- Which distributions count as targets. The Tauri build was verified on Fedora 43 (`x86_64` and `aarch64`) and the Linux testbed ran on Raspberry Pi OS (GNOME and labwc).
- Whether the CI checks of core and platform on Linux and Windows (see the CI todo) come first as a cheaper step.
