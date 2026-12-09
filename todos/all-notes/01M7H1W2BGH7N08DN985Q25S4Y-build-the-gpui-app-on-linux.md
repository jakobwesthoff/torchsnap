---
title: "Build the GPUI app on Linux"
kind: feature
component: platform
origin: discussion
tags: [linux, gpui-rewrite]
---
# Build the GPUI app on Linux

Torchsnap builds on macOS only. Linux comes later (decided 2026-11-15, when the app moved from Tauri to GPUI): `crates/torchsnap-platform/src/unsupported/` answers every window, tray, hotkey and login item call with `PlatformError::Unsupported`, and CI (`.github/workflows/ci.yml`) runs `just fullcycle` on macOS only. Off macOS, CI's `portable` job only runs `cargo check --locked --tests -p torchsnap-base -p torchsnap-storage -p torchsnap-gadget-services -p torchsnap-gadget-runtime -p torchsnap-builtin-gadgets -p torchsnap-gadget-host -p torchsnap-updates -p torchsnap-control -p torchsnap-install -p torchsnap-platform` on `ubuntu-latest` and `windows-latest` (`if: !github.event.repository.private`; the repository is public on 2026-12-05, so the job runs), and `just check-portable` does the same locally. Since 2026-11-25 the whole root workspace, `torchsnap-ui` and `torchsnap-app` included, passes `cargo check --workspace --tests` on Linux, with the macOS-only parts switched off as listed under "Switched off on Linux" below. This todo is the work of getting the app to build, start and show a window on Linux. The launcher display, the tray, the hotkeys and the packaging are separate todos that build on it.

## Scope

- Build `torchsnap-gadget-host`, `torchsnap-ui` and `torchsnap-app` on Linux, on X11 and Wayland, with the system packages GPUI's Linux backends need.
- A development recipe that starts the app on Linux, next to the macOS one.
- A written build guide for Linux. The Fedora howto of the Tauri build is deleted (`66b80565`), so no Linux guide exists today.
- The tray crates (`tray-icon`, `muda`) sit in the macOS-only dependency table of `crates/torchsnap-platform/Cargo.toml`, whose comment says they need GTK on Linux; a Linux tray moves them into a Linux table with the GTK packages.
- The tray needs its own icon asset on Linux. `assets/tray-icon/tray-icon-template.png` is a macOS template mask, and GTK AppIndicator draws raw pixels, so the mask shows as a flat shape. Candidates are `assets/snappy-tray-template-3.svg` (scales to any top-bar height) or a coloured version of it. Jakob wants the macOS look (2026-10-23), to be judged on light and dark top bars. GNOME shows no tray icon without the AppIndicator extension and `libayatana-appindicator3` at run time, and the GNOME HIG discourages persistent status icons, so whether the tray is part of the product on GNOME stays open for the tray todo.

## Switched off on Linux

The first Linux build of the tests (2026-11-25) switched these macOS-only parts off with `cfg`, so the workspace checks and tests on Linux. Each needs a Linux counterpart before the app is done on Linux:

- `crates/torchsnap-app/src/shell/key_source.rs`: off macOS, `accelerator_name` is a stub that returns `None`. `torchsnap_platform::macos::key_capture` exists on macOS only, and the Linux key capture (`Unsupported`) reports no key at all. A Linux key capture needs a name table for its own key codes. The table belongs next to the capture in torchsnap-platform, and the stub goes with it.
- `crates/torchsnap-app/src/test_support/mock_launcher_tests.rs`, `app_icons_come_from_the_workspace`: built on macOS only. It asks the real workspace for the icon of `/System/Applications/Calculator.app`. It needs a Linux twin once app icons come from the icon theme.
- The screenshot harness runs on Linux since 2026-11-27, with the ring, font, emoji and visual tests. Its emoji come from a bitmap Noto Color Emoji it loads by path, since GPUI draws Fedora's COLRv1 emoji font as nothing: [Show emoji on Linux, where GPUI draws no COLRv1 glyphs](01M8EWTF5R9N7EMTY3XVZXP87B-show-emoji-on-linux-where-gpui-draws-no-colrv1-glyphs.md).
- The tool tests in `tools/tests/` that need macOS are skipped elsewhere. Each module names its reason in `MACOS_ONLY`:
  - the release and bundle recipes are `[macos]` (`test_release_recipe`, one test of `test_bundle_recipe`, two of `test_cutover_recipes`);
  - `test_verify_bundle` and `test_bundle_app` build Mach-O stubs with `cc -arch arm64`;
  - `tools/test-instance-socket` reads `getconf DARWIN_USER_TEMP_DIR`, so its own socket tests and those of `test_bench_memory`, `test_bench_speed` and `test_update_rehearsal` skip;
  - `FullcycleTest` of `test_doctor_coverage` skips, since `just fullcycle` ends in `just bundle-smoke`, so `just fullcycle` itself fails on Linux.

  A Linux build needs a `fullcycle` without the bundle step and a socket location for test instances; [Decide the control socket's Linux location and the control API's authentication](01KWH4J9BPTRAYF451YZD2145V-decide-the-control-sockets-linux-location-and-the-control-apis.md) holds the latter.

## Linux testbed follow-ups

The testbed code (`tools/linux-testbed/`, `tools/linux-build/`, `tools/bench-memory-cycles`, `just/linux-testbed.just` and the docs and tests that go with them) is not on main. It is attached to this todo as one diff of its 49 commits against main of 2026-10-24 (`linux-testbed-2026-10-24.patch`, 780 KB, Tauri era, apply with `git apply` on a checkout of `99edde34c`). The items below came from the Linux testbed work of 2026-10-23 and 2026-10-24.

- GNOME screen shield: it can come up on its own (`org.gnome.ScreenSaver` `GetActive` true, seen 2026-10-23) and makes every Shell Eval recipe fail (testbed-eval, testbed-windows, testbed-launcher-state) until a pointer move clears it. Nothing checks for it: session-ready and the self-test assume an unlocked session. Fix: check `GetActive` in session-ready and in the recipes that need Shell, and wake with a pointer move or fail with a clear message. Check whether self-test item U (it turns idle and blanking back to defaults for a moment) opens a window in which the shield can start; the cause is not known.
- Recording options: testbed-record-start (`tools/linux-testbed/pi/testbed-pi` `cmd_record_start`, gnome-record) takes only a name. Full 4K screen recording gave about 10 fps in bursts; an area recording through ScreencastArea with framerate 60 gave about 25 fps on a 1280x800 headless monitor, and 3 to 5 frames per show on an area of the 4K desktop, so the encoder limits the rate. Fix: options `--framerate N` and `--area X,Y,W,H` on record-start (Mac side `tools/linux-testbed/testbed`, Pi side testbed-pi and gnome-record), and a self-test item that records a short area clip and checks the frame count with ffprobe. Flicker checks still combine the recording with GNOME Shell's after-paint log and the page's frame log, since a flash shorter than the frame gap can be missed.
- testbed-windows printed `[]` while a bench-memory app ran (2026-10-24). Cause not established: the launcher was hidden when the list was taken, or the bench-started binary gets a WM class other than torchsnap (`app_windows_js` in `tools/linux-testbed/pi/desktop-gnome.sh`). Reproduce with the launcher shown and hidden, print every window actor's WM class, and say in the recipe help that it lists mapped windows only if hidden windows are the cause.
- testbed-build deploys a debug build only. Add `--release` recorded in the machine's build record, so testbed-app-start and testbed-bench-memory run the release binary. The debug build adds about 37 MiB of file pages to the UI process.
- `tools/bench-memory-windows`: the launcher-hide and launcher-close scenarios check no pixels, while the window scenarios do (`--check-pixels`). The todo "Check that each launcher memory cycle paints a different mascot" carries the same check; do it once. Fix: take one `window.screenshot` of main after the first open of launcher-close and run it through `tools/png-check`; for launcher-hide, if `window.screenshot` cannot reach the panel (see `docs/control-api.md`), say so in the script header. Add the cases to `tools/tests/test_png_check.py`.
- testbed-stop-all fails switching tray support back to its initial state with "the AppIndicator extension did not become INACTIVE" (2026-10-24), possibly because the extension was already off. Fix: treat "already in the recorded state" as success, and reproduce with the extension already off first.
- After a Pi reboot, the AppIndicator extension that was never enabled in that boot reports INITIALIZED, which is also off, so `desk_tray_switch off` in `tools/linux-testbed/pi/testbed-pi` times out and stop-all reports an error (self-test item R, 2026-10-24). Fix: accept INITIALIZED as off in `desk_tray_switch`, with a test that feeds it that state.
- Two clipboard storage tests in `crates/torchsnap-builtin-gadgets/src/clipboard/storage.rs` fail in the Linux arm64 build container (`tools/linux-build`): `opening_the_state_survives_a_sweep_that_fails` and `a_file_that_cannot_be_deleted_does_not_keep_its_entry`. They make a shard directory 0o555 and expect a failed delete, but the container runs as root, which can delete there (hypothesis, not checked). Fix: first confirm `id -u` in `tools/linux-build`; then make the failure permission-independent, or skip the two tests as root with a message, or run the container's tests as an unprivileged user.

## Open questions

- Which distributions count as targets. The Tauri build was verified on Fedora 43 (`x86_64` and `aarch64`) and the Linux testbed ran on Raspberry Pi OS (GNOME and labwc).
- Whether CI's `portable` job grows to `torchsnap-ui` and `torchsnap-app` once their system packages are known, as a cheaper step before a full Linux build (the todo "Extend CI with full app builds on Linux and Windows and release builds on tag push" holds the job's state).
- Whether the container build of the Tauri-era testbed (see the attached diff) is revived. If so, avoid its stale-binary bug: it copied every checkout into one shared work volume with `rsync -a`, which keeps mtimes, so cargo skipped a file whose edit predated the volume's last build. A work volume per checkout, or a copy that stamps changed files with the copy time, avoids it.
