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
- A written build guide for Linux. The Fedora howto of the Tauri build is deleted (`d360355d`), so no Linux guide exists today.
- The `torchsnap-core` lib tests crashed with SIGBUS on Linux in the Tauri-era container build, and the test is unchanged. `corrupt_cache_file_triggers_recompile` in `crates/torchsnap-core/src/wasm/runtime/cached_component.rs` overwrites the cache file with `std::fs::write` while `cached` still holds its memory-mapped component. The write truncates the same inode, and touching a mapped page past the new end raises SIGBUS on Linux. macOS does not crash. Fix by dropping `cached` first or by replacing the file through rename, as the app does. Read in the code, not proven by a run (2026-10-24), so run the lib tests on Linux without a skip once the build works.
- The tray needs its own icon asset on Linux. `assets/tray-icon/tray-icon-template.png` is a macOS template mask, and GTK AppIndicator draws raw pixels, so the mask shows as a flat shape. Candidates are `assets/snappy-tray-template-3.svg` (scales to any top-bar height) or a coloured version of it. Jakob wants the macOS look (2026-10-23), to be judged on light and dark top bars. GNOME shows no tray icon without the AppIndicator extension and `libayatana-appindicator3` at run time, and the GNOME HIG discourages persistent status icons, so whether the tray is part of the product on GNOME stays open for the tray todo.

## Open questions

- Which distributions count as targets. The Tauri build was verified on Fedora 43 (`x86_64` and `aarch64`) and the Linux testbed ran on Raspberry Pi OS (GNOME and labwc).
- Whether the CI checks of core and platform on Linux and Windows (see the CI todo) come first as a cheaper step.
- Whether the container build of the Tauri-era branch `linux-testbed` is revived. If so, avoid its stale-binary bug: it copied every checkout into one shared work volume with `rsync -a`, which keeps mtimes, so cargo skipped a file whose edit predated the volume's last build. A work volume per checkout, or a copy that stamps changed files with the copy time, avoids it.
