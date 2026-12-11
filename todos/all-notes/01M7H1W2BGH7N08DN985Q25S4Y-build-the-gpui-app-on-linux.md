---
title: "Build the GPUI app on Linux"
kind: feature
component: platform
origin: discussion
tags: [linux, gpui-rewrite]
---
# Build the GPUI app on Linux

Linux came after macOS (decided 2026-11-15, when the app moved from Tauri to GPUI). Since 2026-11-25 the whole root workspace, `torchsnap-ui` and `torchsnap-app` included, passes `cargo check --workspace --tests` on Linux, with the macOS-only parts switched off as listed under "Switched off on Linux" below. `crates/torchsnap-platform/src/unsupported/` still answers every window, tray, hotkey and login item call with `PlatformError::Unsupported`. Off macOS, CI's `portable` job only runs `cargo check --locked --tests -p torchsnap-base -p torchsnap-storage -p torchsnap-gadget-services -p torchsnap-gadget-runtime -p torchsnap-builtin-gadgets -p torchsnap-gadget-host -p torchsnap-updates -p torchsnap-control -p torchsnap-install -p torchsnap-platform` on `ubuntu-latest` and `windows-latest` (`if: !github.event.repository.private`; the repository is public on 2026-12-05, so the job runs), and `just check-portable` does the same locally. This todo is what remains of getting the app to build and run on Linux: the development recipe, the build guide and the Linux twins of the switched-off parts. The launcher window, the hotkeys, the tray and the packaging are separate todos.

Decided 2026-12-10, Jakob: the Linux test desktop is a QEMU/KVM VM on mother with a Fedora Workstation guest (GNOME), installed by kickstart, images on `/data`; Wayland comes first, and no distribution is promised beyond best effort. The plan todo has the full list.

## Scope

- A development recipe that starts the app on Linux, next to the macOS one.
- A written build guide for Linux, with the system packages GPUI's Linux backends need. The Fedora howto of the Tauri build is deleted (`66b80565`), so no Linux guide exists today.
- The Linux twins listed next.

## Switched off on Linux

The first Linux build of the tests (2026-11-25) switched these macOS-only parts off with `cfg`, so the workspace checks and tests on Linux. Each needs a Linux counterpart before the app is done on Linux:

- `crates/torchsnap-app/src/shell/key_source.rs`: off macOS, `accelerator_name` is a stub that returns `None`. `torchsnap_platform::macos::key_capture` exists on macOS only, and the Linux key capture (`Unsupported`) reports no key at all. A Linux key capture needs a name table for its own key codes. The table belongs next to the capture in torchsnap-platform, and the stub goes with it. On Wayland the portal owns the shortcut binding (see the global shortcut todo), so the recorder may not need it there.
- `crates/torchsnap-app/src/test_support/mock_launcher_tests.rs`, `app_icons_come_from_the_workspace`: built on macOS only. It asks the real workspace for the icon of `/System/Applications/Calculator.app`. It needs a Linux twin once app icons come from the icon theme (the app discovery todo).
- The screenshot harness runs on Linux since 2026-11-27, with the ring, font, emoji and visual tests. Its emoji come from a bitmap Noto Color Emoji it loads by path, since GPUI draws Fedora's COLRv1 emoji font as nothing: [Show emoji on Linux, where GPUI draws no COLRv1 glyphs](01M8EWTF5R9N7EMTY3XVZXP87B-show-emoji-on-linux-where-gpui-draws-no-colrv1-glyphs.md).
- The tool tests in `tools/tests/` that need macOS are skipped elsewhere. Each module names its reason in `MACOS_ONLY`:
  - the release and bundle recipes are `[macos]` (`test_release_recipe`, one test of `test_bundle_recipe`, two of `test_cutover_recipes`);
  - `test_verify_bundle` and `test_bundle_app` build Mach-O stubs with `cc -arch arm64`;
  - `tools/test-instance-socket` reads `getconf DARWIN_USER_TEMP_DIR`, so its own socket tests and those of `test_bench_memory`, `test_bench_speed` and `test_update_rehearsal` skip;
  - `FullcycleTest` of `test_doctor_coverage` skips, since `just fullcycle` ends in `just bundle-smoke`, so `just fullcycle` itself fails on Linux.

  A Linux build needs a `fullcycle` without the bundle step and a socket location for test instances; [Decide the control socket's Linux location and the control API's authentication](01KWH4J9BPTRAYF451YZD2145V-decide-the-control-sockets-linux-location-and-the-control-apis.md) holds the latter.

## Open questions

- Two clipboard storage tests in `crates/torchsnap-builtin-gadgets/src/clipboard/storage.rs`, `opening_the_state_survives_a_sweep_that_fails` and `a_file_that_cannot_be_deleted_does_not_keep_its_entry`, failed in the Linux arm64 build container of the Tauri-era testbed. They make a shard directory 0o555 and expect a failed delete, but the container ran as root, which can delete there (hypothesis, not checked). Check whether they pass as an unprivileged user and as root on the VM, and if not, make the failure permission-independent or skip them as root with a message.
- Whether CI's `portable` job grows to `torchsnap-ui` and `torchsnap-app` once the build guide lists the system packages (the todo "Extend CI with full app builds on Linux and Windows and release builds on tag push" holds the job's state).

The Tauri-era testbed (`tools/linux-testbed/` and the docs and tests that go with it, never on main) stays attached to this todo as one diff of its 49 commits against main of 2026-10-24 (`linux-testbed-2026-10-24.patch`, 780 KB, apply with `git apply` on a checkout of `99edde34c`). The VM of the plan replaces it as the test desktop.

## The app opens no window on Linux yet (2026-12-10)

Seen in the GNOME test VM (`tools/linux-vm/`, branch `linux-vm`): the app starts, the control socket answers, `window.open settings` returns ok, but no window appears and the process maps no Wayland, X11 or Vulkan library. Cause, read in the crate sources: `gpui_platform` 0.3.0 depends on `gpui_platform_linux` with `default-features = false` and passes on only its own `wayland` and `x11` features. The workspace enables only `font-kit` on `gpui_platform` (`Cargo.toml`), so neither backend is compiled in and `current_platform` falls back to the headless platform. Fix: enable `wayland` and `x11` on `gpui_platform` for Linux, with the licence check of every crate they pull in. The launcher needs the Linux `NativeWindow` work of the launcher todo on top, since the unsupported platform's `prepare_panel` and `set_frame` refuse.

## Build packages on Fedora (2026-12-10)

With GPUI's `wayland` and `x11` features on, a Linux build needs the headers of `libxcb-devel`, `libxkbcommon-devel`, `libxkbcommon-x11-devel` and `fontconfig-devel` (`dnf install` pulls 36 more packages with them, about 59 MiB). Without them clippy stops at `yeslogic-fontconfig-sys` and the link fails on `-lxcb` and `-lxkbcommon-x11`. Installed on the development machine and built without workarounds on 2026-12-10. The build guide of this todo lists them.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
