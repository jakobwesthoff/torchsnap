# What a first Linux release is missing

Read from the `linux-port` worktree (branch from `main`, HEAD `4bee5701c`) and `origin/linux-testbed`. Nothing was built or run for this document. "Unsupported" means the call returns `PlatformError::Unsupported`. Sizes (S, M, L) are my estimates, not measured.

First target: GNOME on Wayland. Step 2: KDE Plasma, XFCE and other large desktops (Jakob's decision for this port). The decisions of 2026-12-10 are in section 6; the plan todo 01M9FYKC9TSP8QMV13R1WWRHME (Ship a first Linux release) orders the work.

## 1. Summary

Where the app stands: it compiles and its tests pass on Linux, but on Linux the app runs on `Platform::unsupported()` and `MainThreadPlatform::unsupported()` (`crates/torchsnap-app/src/platform.rs:137-139`). Every service in `crates/torchsnap-platform/src/unsupported/` refuses its call, and only `macos/` holds real implementations (`crates/torchsnap-platform/src/lib.rs:32-38`). No Linux module exists, so nearly the whole platform layer is new work. The GPUI rewrite helped with the UI, the text system, the renderer, the Wayland and X11 windowing and the portal settings. It did not help with the services above.

### Must have for a first Linux release (GNOME Wayland)

1. Linux window layer: show the launcher where GNOME places it, take focus, close on focus loss (`NativeWindow`, unsupported). Todo 01KMH12N6QN7N3MTE2ABQP9ZQ9.
2. Global shortcut: a keyboard shortcut the user defines in the desktop runs the executable, and a second start toggles the launcher (item 6). The GlobalShortcuts portal (`Hotkeys`, unsupported) comes after the first release. Todo 01KPV9HWX9RS2HRDBJCVH1YPWP.
3. App discovery from `.desktop` files, with icons from the icon theme (`AppDiscovery`, `Icons`, unsupported). Todo 01M9FYQ0EXW9MYZS43HJ7AEZ96.
4. Opener: open URL, open path, reveal in file manager (`Opener`, unsupported). Todo 01M9FYQ0KJZYX70PBRC9BZ4BFT.
5. Resources: the bundle layout lookup (`Resources` returns `None` on Linux), without which bundled gadgets, mascots and licence files are not found. Todo 01M9FYQ0RGBQKZJ9083THNWC3Q.
6. Single instance and control socket location (`single_instance::guard` returns `None` on Linux, so a second start runs a second app). Todo 01M9FYQ0X8AW8P8DVCND87Z4WS (guard and the location of both sockets).
7. Log directory: `AppDirs` hard-codes `~/Library/Logs/Torchsnap` on every OS. Todo 01M9FYQ127ESJ97NQY56QW81SX.
8. Emoji: GPUI draws Fedora's COLRv1 emoji font as nothing. Todo 01M8EWTF5R9N7EMTY3XVZXP87B.
9. Packaging: a build recipe, a Linux bundle layout, `.desktop` file, icon, a release recipe and the feed entry, as an AppImage and a tarball. Todos 01M9FYQ1AQRSPYT5TRHR0ADQ75 and 01M9FYQ25CPHQJ30KT0M8TGB9N (icon).
10. Settings and Quit as launcher commands, since the first release has no tray. The commands "Quit Torchsnap" and "Settings" exist in `crates/torchsnap-builtin-gadgets/src/commands.rs` without a platform condition. What remains is to check that they work on Linux and that a second start shows the launcher in front (todos 01KMH12N6QN7N3MTE2ABQP9ZQ9 and 01M9FYQ0X8AW8P8DVCND87Z4WS).
11. Moved out of the first release by decision 11 in section 6. Text fixes for macOS-only wording: "menu bar", "Dock", "Finder", "macOS" in the update window. Todos 01M9ATM3C8290YX8X7CW79MY5F (Finder labels, decision) and 01M9FYQ1EZTJTRPB98AHVV9G8Z (the rest).
12. Command capability on Linux: a macOS `PATH` is fixed in the code (`command.rs:1126`). Todo 01M5DN71VBN0H0AVSQT2GMDK49 (decision).
13. Update check that only notifies with a download link. Todo 01M9FYQ215FQZ8YMJ0S95GERH8.
14. Awake gadget hidden on Linux. Todo 01M9FYQ1KS4SPCB9MZJSMJVQ5A.

### Should have

- Clipboard service (`write_text`, `has_type`) and a Wayland-native clipboard watcher. Todo 01KPV8Y2MB5HT7SP63DGEY3NHG for the watcher, 01M9FYQ1697BA58S218GZG9FMS for the service.
- Login item (autostart through an XDG autostart entry or the Background portal). Todo 01M9FYQ1697BA58S218GZG9FMS.
- System commands (lock, suspend, restart, shut down, log out). Todo 01M5Q6BWVG919KRWNQXR2T033N.
- System settings panes. Todo 01M5Q6BWT7QFZP9T6ZYMS7VBYF.
- Key capture for the shortcut recorder (`KeyCapture`, unsupported). Part of todo 01M7H1W2BGH7N08DN985Q25S4Y.
- `.torchsnap` file type registration. Todos 01M399736658AFGK6XV4AB68WR and 01M399736658AFGK6XV4AB68WS.
- CI job that builds the app on Linux. Todo 01KMH1WKMSRENPK98DBKHCQ3CC.
- Visual assets for Linux (icon packaging): todo 01M9FYQ25CPHQJ30KT0M8TGB9N. The remaining missing assets (Windows tray icon, README banner, social preview) are todo 01KMH1H2B95JVTFK76HWYD80KE.

### Later

- Self-update on Linux (AppImage first). Todo 01KMH1AH0J1C2CX7PA39RMP7K0.
- Tray through StatusNotifierItem for desktops that show it (KDE, GNOME with the extension), step 2. Todo 01M9FYQ1WMYRJ0BG7Y04W34HX9.
- Awake gadget backend on Linux (`systemd-inhibit` or the portal `Inhibit`). Its only backend is Amphetamine (`gadgets/awake/src/tests.rs:37-39`). Todo 01M9FYQ1RDCQDH2Q8JNNBHEEZ4.
- KDE Plasma, XFCE, wlroots: X11 hotkey path, layer-shell, desktop-specific commands and panes.
- `torchsnap://` links. Todo 01M399736658AFGK6XV4AB68WT (parked).
- Click-through beside the launcher card on Linux. Todo 01M7J92MXXS7QWVFZ3NP23QS5P.
- The 15 MB left after a first start. Todo 01M9EFSZX21E1YGTBWW43YCAHW.
- Accessibility through AT-SPI. ADR 0038 makes it best effort; todo 01KMH2C7PEM81PX3TWGQHSZ4TJ.
- Flatpak, deb and rpm repositories.

## 2. Platform services

All rows below: macOS file in `crates/torchsnap-platform/src/macos/`, Linux file in `.../src/unsupported/` (all refuse unless the row says otherwise). "GNOME" is step 1, "Step 2" is KDE Plasma, XFCE and others.

| Service | macOS implementation | Linux state | Work needed | Size | Todo |
| --- | --- | --- | --- | --- | --- |
| Launcher window (`NativeWindow`) | `window.rs`: NSPanel, non-activating | Unsupported; `screens()` empty, `cursor()` (0,0) (`unsupported/window.rs`). The launcher asks GPUI for `WindowKind::PopUp`, `focus: false`, transparent (`windows/launcher/window.rs:52`) | Place on the monitor under the cursor, show, take focus, always on top. GNOME: Mutter has no layer-shell (todo 01KMH12N6QN), so a PopUp or normal window plus xdg-activation (GPUI binds it, `gpui_platform_linux .../wayland/client.rs:64`). Step 2: GPUI has `WindowKind::LayerShell` under the `wayland` feature (`gpui-0.3.0/src/platform.rs:3088`) for KDE and wlroots; XFCE/X11: PopUp is override-redirect (`x11/window.rs:518`), where focus and stacking differ again | L | 01KMH12N6QN7N3MTE2ABQP9ZQ9 |
| Hide on focus loss | GPUI `on_focus_lost`, `observe_window_activation` (`windows/launcher/mod.rs:496,579`) | GPUI code, untried on Linux | Verify per desktop. Wayland gives a window no way to place itself, so placement under the cursor needs a different method; GNOME will decide it | M | 01KMH12N6QN7N3MTE2ABQP9ZQ9 |
| Global shortcut (`Hotkeys`) | `hotkeys.rs` over `global-hotkey` 0.8 | Unsupported. `global-hotkey` on Linux is X11 only (todo 01KPV9HWX9RS2HRDBJCVH1YPWP) | First release: none in the app. A keyboard shortcut defined in the desktop runs the executable, a second start toggles the launcher, and the settings explain the setup in place of the recorder. Later (todo): GlobalShortcuts portal through `ashpd` on GNOME and KDE, `global-hotkey` X11 grab on XFCE and X11 sessions; labwc has no portal interface and keeps the desktop keybind | L | 01KPV9HWX9RS2HRDBJCVH1YPWP |
| Key capture (`KeyCapture`) | `key_capture.rs` | Unsupported. `KeyCapture::key_name` is a stub returning `None` (`unsupported/key_capture.rs`) | Name table for Linux key codes. Pointless on Wayland if the portal owns the binding | S | 01M7H1W2BGH7N08DN985Q25S4Y |
| Tray (`Tray`) | `tray.rs` over `tray-icon` and `muda` | Unsupported. The crates sit in the macOS dependency table (`torchsnap-platform/Cargo.toml`) and need GTK on Linux | StatusNotifierItem, a Linux icon (the macOS one is a template mask, `app/src/tray.rs` `ICON_PNG`). Step 2: the first release has no tray, and Settings and Quit are launcher commands. KDE shows SNI natively; GNOME needs the AppIndicator extension; XFCE needs a tray plugin | M | 01M9FYQ1WMYRJ0BG7Y04W34HX9 |
| App discovery (`AppDiscovery`) | `app_discovery.rs`: `mdfind`, polled every 5 minutes (`builtin-gadgets/src/app_launcher.rs:11`) | Unsupported | Read `.desktop` files from the XDG data dirs (`DiscoveredApp` has name, path, `bundle_id`, `lib.rs:326`). Live updates: inotify on the dirs. Same on every desktop | M | 01M9FYQ0EXW9MYZS43HJ7AEZ96 (macOS twin: 01KXJEARRC1FX4NBDDXZAGVQ0P) |
| Icons (`Icons`) | `icons.rs`: NSWorkspace | Unsupported | Icon theme lookup by `Icon=` name. The trait takes a path (`file_icon_png`), so themed names need a trait change (todo 01M5Q6BWT7QFZP9T6ZYMS7VBYF). Theme differs per desktop | M | 01M5Q6BWT7QFZP9T6ZYMS7VBYF |
| Launching apps | `Opener::open_path` on the `.app` | Unsupported | Launch a `.desktop` entry (`gio launch` or the portal). `bundle_id` used by the App Launcher (`app_launcher.rs:381`) needs a Linux meaning (desktop file id) | M | 01M9FYQ0EXW9MYZS43HJ7AEZ96 |
| Opener (`Opener`) | `opener.rs`: `open(1)` | Unsupported | URL and path: `xdg-open` or the OpenURI portal (GPUI already builds `ashpd` with `open_uri`, `gpui_platform_linux/Cargo.toml:91-100`). Reveal: FileManager1 D-Bus or the portal `OpenDirectory`. File manager differs per desktop | M | 01M9FYQ0KJZYX70PBRC9BZ4BFT (see 01KWH4J9BPTRAYF451YZD2145N for the root-constraint rules the Opener must keep) |
| Clipboard write (`Clipboard`) | `clipboard.rs`: NSPasteboard | Unsupported | `write_text` and `has_type` (concealed type check) for X11 and Wayland | M | 01M9FYQ1697BA58S218GZG9FMS |
| Clipboard watch (gadget) | `clipboard-rs` 0.3 (`builtin-gadgets/Cargo.toml:24`) | Works only through XWayland (todo 01KPV8Y2MB5HT7SP63DGEY3NHG); fails without a reachable X server (`clipboard/mod.rs:157`) | `wl-clipboard-rs` or data-control, with fallback. Needs data-control protocol on the compositor, unverified for Mutter (todo) | M | 01KPV8Y2MB5HT7SP63DGEY3NHG |
| Login item (`LoginItem`) | `login_item.rs` | Unsupported | XDG autostart file or Background portal. Same on every desktop | S | 01M9FYQ1697BA58S218GZG9FMS |
| System appearance (`SystemAppearance`) | `appearance.rs`: Reduce Motion | Answers `false`, never changes (`unsupported/appearance.rs`) | Read `org.gnome.desktop.interface enable-animations` or the portal setting. GPUI already reads the portal color scheme (`xdg_desktop_portal.rs:225`) | S | none |
| Single instance (`SingleInstance`) | `single_instance.rs`: socket in the user temp dir | `guard()` returns `None` (`app/src/single_instance.rs:129-132`), the trait refuses | Socket in `$XDG_RUNTIME_DIR`, forwarding of args, peer uid check. Snap and Flatpak would block it (todo 01M399736658AFGK6XV4AB68WR) | M | 01M9FYQ0X8AW8P8DVCND87Z4WS |
| Control socket | `process_control_socket`, `prepare_socket_dir` | In the data dir `~/.local/share/app.torchsnap` (`control_host.rs:114-126,251-259`) | Move to the private directory below `$XDG_RUNTIME_DIR`, with the single-instance socket (decided 2026-12-10), and update `docs/control-api.md`, which names the macOS path | S | 01M9FYQ0X8AW8P8DVCND87Z4WS |
| Resources (`Resources`) | `resources.rs`: `Contents/Resources`, `TORCHSNAP_RESOURCE_DIR`, debug checkout | Returns `None`; release builds have no checkout fallback (`macos/resources.rs`, `checkout_root`) | Linux layout (for example `share/torchsnap` next to `bin/`) and its lookup | S | 01M9FYQ0RGBQKZJ9083THNWC3Q |
| Bundle installer (`BundleInstaller`) | `bundle.rs`: atomic swap of the `.app` | Unsupported | Not needed if the first release only notifies (section 3) | L | 01KMH1AH0J1C2CX7PA39RMP7K0 |
| Alerts (`Alerts`) | `alerts.rs`: NSAlert | Unsupported | A GPUI window or a portal dialog for start failures. Without it a failed start is silent | S | none |
| Scripts (`Scripts`), `ApplicationLookup` | AppleScript, bundle id lookup | Unsupported | `run_apple_script` only serves macOS system commands; drop or leave. Lookup by desktop id if a gadget needs it | S | none |
| `SystemInfo` | `system.rs` | `locale` none, `os_version` unsupported | Locale from the environment, kernel or distro version only if the feed needs it | S | none |
| System commands gadget | `system_commands/macos_commands/` | Registers with no commands (`system_commands/mod.rs:78-80`) | `loginctl lock-session`, `systemctl suspend`, restart, power off, log-out per desktop. GNOME first; KDE, XFCE use other session commands (todo). Remove the `expect(dead_code)` at `mod.rs:121` | M | 01M5Q6BWVG919KRWNQXR2T033N |
| Settings panes | `settings_discovery.rs` | Unsupported | `.desktop` files of the panels, GNOME first; KDE `systemsettings`, `kcmshell6` later (todo) | M | 01M5Q6BWT7QFZP9T6ZYMS7VBYF |
| Command confinement | `COMMAND_PATH` has `/opt/homebrew/bin` (`gadget-services/src/caps/command.rs:1126`), `DYLD_*`, `__CF_USER_TEXT_ENCODING` | Same values on Linux | Linux constants or switch the capability off. The bundled gadgets that need it were not checked | S to M | 01M5DN71VBN0H0AVSQT2GMDK49 |
| Download provenance | `provenance.rs:67` reads the quarantine xattr | Returns `None` (`provenance.rs:108`) | Optional: `user.xdg.origin.url` | S | none |
| Fonts and emoji | embedded Inter and Geist Mono (`packaging/macos/resources.manifest`) | Text works; COLRv1-only emoji font draws as empty space (todo 01M8EWTF5R9N7EMTY3XVZXP87B) | Ship the bitmap Noto Color Emoji (10.7 MB, OFL-1.1) as a fallback; whether COLRv1 can be fixed without patching GPUI, or an installed font used first, is open | M | 01M8EWTF5R9N7EMTY3XVZXP87B |
| Paths and logs | `dirs` crate; log in `~/Library/Logs/Torchsnap` | Data `~/.local/share/app.torchsnap`. Log dir is the macOS string on Linux (`torchsnap-base/src/app_dirs.rs:81`) | `$XDG_STATE_HOME/app.torchsnap` (decided 2026-12-10, with `settings.json` in the config dir and `compile-cache` and `crash.log` moved). Fix the doc comment at `file_log.rs:5`; `paths.rs:117-120` already treats `/Library/` as foreign | S | 01M9FYQ127ESJ97NQY56QW81SX |
| Key labels | Cmd glyphs | `host_os()` returns `Linux` off macOS (`ui/src/keys.rs:311-316`); `keymap.rs` has nine `cmd-` bindings (count by `rg -c`) | Check the `cmd-` bindings map to Ctrl on Linux | S | none |
| Accessibility | VoiceOver, ADR 0038 | No AT-SPI work recorded | GPUI builds its tree only with assistive technology connected (ADR 0038). Not a release gate | later | 01KMH2C7PEM81PX3TWGQHSZ4TJ |
| Notifications, keychain | Not used (no matching dependency in any `Cargo.toml`) | n/a | None | none | none |
| File and scheme types | `Info.plist.in` | Nothing | MIME XML, `.desktop` `MimeType=`, `Exec=%F` (todo WR) | S | 01M399736658AFGK6XV4AB68WR/WS/WT |

macOS-only text a Linux user sees:

- Welcome: "lives in your menu bar" (`windows/welcome/pages.rs:44`).
- Settings, General: "Show in Dock", "Keeps the Torchsnap icon in the Dock ... and shows a menu bar" (`pages/general.rs:70-71,383`). The Dock model (`dock.rs`) has no meaning without NSApplication.
- Settings, Developer: "Show in Finder" (`pages/developer.rs:235-236`), and "Reveal in Finder" in `shared/launcher_parts/slots.rs` and `app_launcher.rs` (todo 01M9ATM3C8290YX8X7CW79MY5F).
- Update window: "needs macOS", "This Mac cannot take the update" (`windows/update/words.rs:111-113,143`).
- `Scripts::run_apple_script` backs the system commands (`adapters/system.rs:112`).

## 3. Packaging and release

What macOS does today (sources in `CLAUDE.md`, `just/`, `tools/`, `packaging/macos/`):

- `just bundle` assembles `Torchsnap.app` from `packaging/macos/resources.manifest`, with `[macos]` recipes (`just/bundle.just`). The manifest lists icons, bundled gadget archives from `gadgets/bundled.toml` (seven ids), `mascots.pack`, font and icon licences, `Rust-crates.txt`, `THIRD-PARTY-NOTICES`, `ACKNOWLEDGEMENTS.txt` (`packaging/macos/required-resources.txt`).
- The compile helper (`torchsnap-helper-compile`, `packaging/helpers.toml`) must lie next to the executable (`torchsnap-base/src/helper/program.rs:49,91`).
- `sign-bundle`, `notarize-app`, DMG build, and `release-build` and `release-publish` are `[macos]` (`just/release.just:126,443`). Releases are local, never from CI (ADR 0024, `CLAUDE.md`).
- The update feed `release.json` has one platform `darwin-aarch64` (`tools/release-feed:43`); the client tries `darwin-<arch>-app`, then `darwin-<arch>` (`torchsnap-updates/src/feed.rs:16,242`). Archives are signed with `torchsnap-sign-update` (a Rust workspace member, so it is portable) and the pinned key is `packaging/updater/pubkey.txt`.
- `tools/verify-bundle` and `tools/bundle-app` build Mach-O stubs in their tests (todo 01M7H1W2BGH7N08DN985Q25S4Y, "Switched off on Linux").
- CI: `fullcycle` on `macos-latest` and a `portable` job that only `cargo check`s ten crates on `ubuntu-latest` and `windows-latest` (`.github/workflows/ci.yml`). `torchsnap-ui` and `torchsnap-app` are not built on Linux in CI.

What a Linux release needs:

1. A `bundle`-like recipe for Linux and a layout, plus a Linux `Resources` lookup. Files: the same resource list without `.icns` and `Assets.car`; an SVG or PNG icon set (`assets/app-icon/snappy-emblem-flat.svg` is the likely candidate, not final, todo 01M9FYQ25CPHQJ30KT0M8TGB9N), a `.desktop` file, a MIME XML. Todos 01M9FYQ1AQRSPYT5TRHR0ADQ75 and 01M9FYQ0RGBQKZJ9083THNWC3Q.
2. Build environment. This machine is Fedora (`Linux 7.2 fc45`); the Tauri build was verified on Fedora 43 (todo 01M7H1W2BGH7N08DN985Q25S4Y). GPUI's wgpu renderer builds Vulkan and GLES backends (`gpui_renderer_wgpu-0.3.0/Cargo.toml:167-173`), so users need a working GPU driver. The glibc a release links against is set by the build machine; a container on the oldest supported distro fixes it (my recommendation, not in the repo).
3. `verify-bundle`, `bundle-app`, `fullcycle` (its last step `bundle-smoke` fails on Linux, todo 01M7H1W2BGH7N08DN985Q25S4Y) need Linux variants, and the `just` recipes need platform gating (todo 01M9076G6Z74M9XNGHZAR0T2T7 reworks them).
4. Licences: `tools/generate-licences` and `packaging/licences/about.toml` already cover the shipped crates; check that the Linux target adds no crate outside the accepted list (GPUI's Linux backends pull wayland, x11rb, ashpd, wgpu). `THIRD-PARTY-NOTICES` and the emoji font (OFL-1.1) travel with the package.
5. Signing: macOS signing and notarisation do not apply. The update archive signature does. A package signature (deb, rpm, AppImage) would be new.
6. Update feed: add a `linux-x86_64` platform entry, a Linux archive name in `tools/release-feed`, and a notify-only path (decided for the first release, todo 01M9FYQ215FQZ8YMJ0S95GERH8; a Linux `BundleInstaller` stays open in 01KMH1AH0J1C2CX7PA39RMP7K0). Until then the update window reports "not running from an app bundle and cannot update itself. Download the new version instead." (`torchsnap-updates/src/location.rs`, `NotInBundle`).
7. Gadget API snapshot (`just api-snapshot`) and `release-check-version` are platform independent.
8. Architectures: macOS ships arm64 only (CLAUDE.md). Linux ships x86_64 first (section 6). The 2026-10 testbed used Raspberry Pi OS arm64 (todo 01M7H1W2BGH7N08DN985Q25S4Y).

Format facts from the todos (the first release ships an AppImage and a tarball, section 6): only an AppImage can be replaced in place by an own updater; deb, rpm and Flatpak are updated by their package managers (todo 01KMH1AH0J1C2CX7PA39RMP7K0). deb and rpm register the file type system-wide, AppImage needs runtime registration (todos 01M399736658AFGK6XV4AB68WR/WS). Snap and Flatpak block the single-instance endpoint unless the manifest declares it (todo WR).

Lessons from `origin/linux-testbed` that still apply:

- GNOME's screen shield can come up on its own and break Shell-driven tests (testbed todo text, now in todo 01M7H1W2BGH7N08DN985Q25S4Y).
- GNOME shows no tray without the AppIndicator extension (todo 01M7H1W2BGH7N08DN985Q25S4Y).
- A first start leaves memory behind that glibc arenas may hold (todo 01M9EFSZX21E1YGTBWW43YCAHW).
- Not applicable: the branch's ADR 0073 (WebKitGTK image cache) and ADR 0074 (shrink the mapped window before hiding) and `docs/research/linux-launcher-memory.md` measure a WebKitGTK webview, which the GPUI app does not have. Their numbers do not carry over. The main branch uses ADR numbers 73 and 74 for other decisions.
- `docs/Howto-test-on-a-raspberry-pi.md` (branch) holds GNOME provisioning, remote clipboard and tray steps that may help to set up a GNOME test machine.

## 4. Todo review

The verdicts below were applied on 2026-12-10, adjusted to the decisions of section 6: the build todo no longer blocks its dependants (the app builds on Linux), "Support in-app updates on Linux and Windows" is now "Install updates in place on Linux and Windows", and the Linux icon part of the visual assets todo is split into 01M9FYQ25CPHQJ30KT0M8TGB9N (the todo is now "Add the missing visual assets for Windows, the README and GitHub"). The CI todo is `needs-discussion` since its release-build part overlaps with the open CI question in section 6.

| Todo | Verdict | Reason and change |
| --- | --- | --- |
| 01M7H1W2BGH7N08DN985Q25S4Y Build the GPUI app on Linux | Update | The app builds and tests pass on Linux since 2026-11-25 (its own text). Rewrite as the Linux platform plan: what is switched off (still true), system packages, guide. Drop or move the "Linux testbed follow-ups" section: it concerns `tools/linux-testbed`, which is not on `main`, and the Tauri build. The container root-user test item is the only one worth checking against current tests. Dependants (01KMH12N6QN, 01KPV9HW, 01KPV8Y2, 01M5Q6BWVG, 01M5Q6BWT7) lose their depends-on when it closes |
| 01KMH12N6QN7N3MTE2ABQP9ZQ9 Launcher display on Linux | Update | Still the central todo. Text predates GPUI details: add `WindowKind::PopUp`/`LayerShell`, xdg-activation, state that the launcher is a PopUp today, set GNOME Wayland first and list KDE, XFCE as step 2. Replace the `ActivationPolicy` and "tray in WebKit era" remarks. Drop the Depends-on line once the build todo closes |
| 01KPV9HWX9RS2HRDBJCVH1YPWP GlobalShortcuts portal | Update | Design holds. Fix "the app does not build there yet"; note GPUI already depends on `ashpd` 0.13 without `global_shortcuts` (`gpui_platform_linux/Cargo.toml:91-100`), so the licence check is only for the added feature; `Hotkeys` is a main-thread trait while `ashpd` is async. Keep `impact: high`. Re-verify the "GNOME 46+" claim before building |
| 01KPV8Y2MB5HT7SP63DGEY3NHG Wayland clipboards | Update | Still accurate for `clipboard-rs` 0.3.5. State that the platform `Clipboard` service (write, `has_type`) is separate and also missing. Drop the build dependency wording. Should have, not must have |
| 01KMH1AH0J1C2CX7PA39RMP7K0 In-app updates Linux and Windows | Update | Trigger "Linux and Windows releases exist" is about to fire. Split Linux from Windows. Record the first-release decision (notify-only or AppImage self-update), the feed key and `BundleInstaller` work |
| 01KMH1WKMSRENPK98DBKHCQ3CC CI | Update | Says "17 portable crates" while `ci.yml` and `check-portable` list ten (`ci.yml:97`). Linux system packages are now known from the working build, so the "settles" clause can go. Add a Linux job for `torchsnap-ui` and `torchsnap-app`. Keep the tag-push part as a decision (CLAUDE.md says no CI releases) |
| 01M5Q6BWVG919KRWNQXR2T033N System commands | Update | Remove "GPUI app does not build on Linux yet" and the Depends-on. Add GNOME first, KDE/XFCE as step 2. Stays `needs-discussion` for the command list |
| 01M5Q6BWT7QFZP9T6ZYMS7VBYF Settings panes | Update | Same cleanup of the build dependency. The seam and the icon trait problem are accurate (checked in `lib.rs:338-352`) |
| 01M5DN71VBN0H0AVSQT2GMDK49 Command confinement | Keep, update | Facts hold (`command.rs:1126`). "Neither platform ships a release" becomes false when Linux ships. Needs the decision before release, so give it `horizon: next` once Jakob chooses |
| 01KWH4J9BPTRAYF451YZD2145V Control socket location | Update | Still accurate. Now a release item: drop `impact: low`, add the single-instance socket and `$XDG_RUNTIME_DIR` as one decision, and the `docs/control-api.md` path |
| 01M399736658AFGK6XV4AB68WR deb/rpm file type | Keep | Valid once a format is chosen. Add `x-scheme-handler` only with the `torchsnap://` todo |
| 01M399736658AFGK6XV4AB68WS AppImage runtime registration | Keep | Only needed if an AppImage ships |
| 01M399736658AFGK6XV4AB68WT `torchsnap://` | Keep | Parked, unaffected |
| 01M8EWTF5R9N7EMTY3XVZXP87B Emoji on Linux | Update | Still the open must-have. Add the recommendation from section 6. The "not yet seen in a running Linux app" sentence stays true until the window layer exists |
| 01M9ATM3C8290YX8X7CW79MY5F Finder labels | Keep, update | Add the other macOS-only wording from section 2 (menu bar, Dock, `needs_macos`) or file them as a sibling todo |
| 01KMH1H2B95JVTFK76HWYD80KE Visual assets | Update | Revisit trigger ("A Linux or Windows release is prepared") is met for Linux. Drop `horizon: someday` for the Linux part and split Windows out |
| 01M9EFSZX21E1YGTBWW43YCAHW 15 MB on first start | Keep | Measured on the Linux release app (2026-12-09). Not a release blocker |
| 01KXJEARRC1FX4NBDDXZAGVQ0P mdfind polling | Keep | macOS only. Linux discovery gets its own todo |
| 01KWH4J9BPTRAYF451YZD2145N open_path root constraint | Keep | The Linux `Opener` must follow whatever it decides |
| 01M7J92MXXS7QWVFZ3NP23QS5P Click beside the card | Keep | Names X11 shape and Wayland input region for later |
| 01M5PMZ9N2ZCND21RTHVTARPQF Small displays | Keep | Already decides a fixed-size window on Linux |
| 01M906B74DWJKWPBSM0K94XK5X Hide emoji the system font cannot draw | Keep | Linux and Windows rules still open there |
| 01M8EG6PGT2RKZMHCR8B1DE307 Mac checks left by Linux work | Keep | Collects Mac-side follow-ups |

Branch-only todos of `origin/linux-testbed` (webview launcher memory, GDK in control tests, tray icon asset, realize-webview-while-hidden) are about the Tauri build and are obsolete. The cache corruption SIGBUS todo (01M5PM8EJJHQTCYAAHM3X0KG0V on that branch) names a test of the same name that exists on `main` (`gadget-runtime/src/runtime/cached_component_tests.rs:187`). Jakob reports the tests pass on Linux, so I take it as already handled and did not check.

Counts: 14 todos to update, 0 whole todos obsolete (one section of 01M7H1W2 obsolete), 9 keep unchanged or with a one-line note.

## 5. New todos

Filed on 2026-12-10, adjusted to the decisions of section 6. All carry *Part of* the plan 01M9FYKC9TSP8QMV13R1WWRHME ("Ship a first Linux release") except where noted.

1. 01M9FYQ0EXW9MYZS43HJ7AEZ96, "Discover and launch apps and read their icons from .desktop files on Linux" (platform, feature). Includes launching an entry and the themed-icon trait change.
2. 01M9FYQ0KJZYX70PBRC9BZ4BFT, "Open links and paths and reveal them in the file manager on Linux" (platform, feature).
3. 01M9FYQ0RGBQKZJ9083THNWC3Q, "Resolve the resource directory and the compile helper in a Linux install layout" (platform, feature).
4. 01M9FYQ0X8AW8P8DVCND87Z4WS, "Guard the single instance on Linux and forward the launch" (platform, feature). The app already shows the launcher on a forwarded launch without paths, so only the platform service is missing.
5. 01M9FYQ127ESJ97NQY56QW81SX, "Put the log, settings and regenerable files in their XDG directories" (backend, bug).
6. 01M9FYQ1697BA58S218GZG9FMS, "Write the Linux clipboard service and the login item" (platform, feature). Not part of the plan, should have.
7. 01M9FYQ1AQRSPYT5TRHR0ADQ75, "Build, bundle and verify a Linux release" (project, feature, `needs-discussion` for the CI question).
8. 01M9FYQ1EZTJTRPB98AHVV9G8Z, "Show the macOS-only wording per platform" (ui, improvement, blocked by the Finder labels decision).
9. 01M9FYQ1KS4SPCB9MZJSMJVQ5A, "Hide the Awake gadget on Linux" (gadgets, improvement), and 01M9FYQ1RDCQDH2Q8JNNBHEEZ4, "Add a keep-awake backend for the Awake gadget on Linux" (gadgets, feature, `needs-discussion`, not part of the plan).
10. 01M9FYQ1WMYRJ0BG7Y04W34HX9, "Show the Torchsnap tray through StatusNotifierItem on Linux" (platform, feature, `horizon: someday`: step 2, not part of the plan).
11. The todo for reaching Settings and Quit without a tray is not filed. The commands exist already, so the second-start behaviour is part of item 4 and the checks are in 01KMH12N6QN7N3MTE2ABQP9ZQ9.
12. 01M9FYQ215FQZ8YMJ0S95GERH8, "Check for updates on Linux and notify with a download link" (backend, feature).
13. 01M9FYQ25CPHQJ30KT0M8TGB9N, "Choose and package the Linux app icon" (project, feature, `needs-discussion`).

## 6. Decisions

Made on 2026-12-10 (asqr 01M9FY0HXCJ45BKR145PRTPSE5, and in chat).

1. Test desktop: QEMU/KVM VMs on mother with a Fedora Workstation guest (GNOME) installed by kickstart, images on `/data`. KDE and XFCE follow as further images.
2. Distributions: no promise, best effort. Development and the first beta tester are on Fedora.
3. Wayland first. X11 runs (GPUI ships both backends, `gpui_platform_linux/Cargo.toml:32-35`) but gets no work of its own in step 1. X11 is tested with XFCE in step 2.
4. No tray in step 1. Settings and Quit are launcher commands, and a further start of the app, for example from the app grid, opens the launcher and brings it to the front. The StatusNotifierItem tray is step 2.
5. Package format: an AppImage plus a tarball of the same layout. Packaging is the last piece of work. The first beta tester may get a hand-assembled tarball earlier.
6. Updates in the first Linux release: check and notify with a download link, no install.
7. Emoji: ship the bitmap Noto Color Emoji as a fallback (10.7 MB, OFL-1.1 notice, todo 01M8EWTF5R9N7EMTY3XVZXP87B).
8. Architecture: x86_64 first. Whether aarch64 follows is not decided.
9. Release builds: Jakob would build Linux releases in CI, since no notarization is needed.
10. Awake gadget: hidden on Linux in the first release. A backend (`systemd-inhibit` or the portal `Inhibit`) is its own todo, 01M9FYQ1RDCQDH2Q8JNNBHEEZ4.
11. Wording: the first Linux release keeps the macOS wording (Dock, menu bar, Finder). Platform texts come later, possibly with localisation (todos 01M9ATM3C8290YX8X7CW79MY5F and 01M9FYQ1EZTJTRPB98AHVV9G8Z).
12. HiDPI: scale 2 and a fractional scale are tested in the VM before the release.
13. Licences: CC0-1.0 is accepted; `tiny-keccak` comes in through GPUI's X11 input-method crates.

## 7. Still open

- Emoji: whether the missing COLRv1 drawing can be fixed without patching GPUI, and whether Torchsnap can detect an installed emoji font that GPUI can render and use it before it falls back to the shipped font. Recorded in todo 01M8EWTF5R9N7EMTY3XVZXP87B.
- Release builds in CI (decision 9): ADR 0024 keeps every signing key and token off GitHub, and the update feed is signed (ADR 0025). CI would either need the updater key as a secret, or CI builds the artifact only and the local release step verifies it and signs the feed. Recorded in todo 01M9FYQ1AQRSPYT5TRHR0ADQ75.
- Command capability: a Linux `PATH` and locale keys instead of switching the capability off, after checking which bundled or installed gadgets use `command`. None of the seven bundled manifests was inspected. Todo 01M5DN71VBN0H0AVSQT2GMDK49.
- Minimum versions: the repo names none for Linux. `openat2` needs Linux 5.6 but falls back (`torchsnap-base/src/fs_read.rs:125`). Recommendation: take the minimum from the oldest distribution the release supports and record it as an ADR next to ADR 0065 (macOS 12).
- The build environment of releases: a container on the oldest supported distribution fixes the glibc a release links against (recommendation, not decided). It belongs to the CI question above.
