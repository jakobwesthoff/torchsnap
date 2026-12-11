# What a first Linux release is missing

Read from the `linux-port` worktree (branch from `main`, HEAD `7e52127dd`) and `origin/linux-testbed`. Nothing was built or run for this document. "Unsupported" means the call returns `PlatformError::Unsupported`. Sizes (S, M, L) are my estimates, not measured.

First target: GNOME on Wayland. Step 2: KDE Plasma, XFCE and other large desktops (Jakob's decision for this port).

## 1. Summary

Where the app stands: it compiles and its tests pass on Linux, but on Linux the app runs on `Platform::unsupported()` and `MainThreadPlatform::unsupported()` (`crates/torchsnap-app/src/platform.rs:137-139`). Every service in `crates/torchsnap-platform/src/unsupported/` refuses its call, and only `macos/` holds real implementations (`crates/torchsnap-platform/src/lib.rs:32-38`). No Linux module exists, so nearly the whole platform layer is new work. The GPUI rewrite helped with the UI, the text system, the renderer, the Wayland and X11 windowing and the portal settings. It did not help with the services above.

### Must have for a first Linux release (GNOME Wayland)

1. Linux window layer: show the launcher on the active monitor, take focus, hide on focus loss (`NativeWindow`, unsupported). Todo 01KMH12N6QN7N3MTE2ABQP9ZQ9.
2. Global shortcut through the GlobalShortcuts portal (`Hotkeys`, unsupported). Todo 01KPV9HWX9RS2HRDBJCVH1YPWP.
3. App discovery from `.desktop` files, with icons from the icon theme (`AppDiscovery`, `Icons`, unsupported). No todo.
4. Opener: open URL, open path, reveal in file manager (`Opener`, unsupported). No todo.
5. Resources: the bundle layout lookup (`Resources` returns `None` on Linux), without which bundled gadgets, mascots and licence files are not found. No todo.
6. Single instance and control socket location (`single_instance::guard` returns `None` on Linux, so a second start runs a second app). Todo 01KWH4J9BPTRAYF451YZD2145V covers the socket only.
7. Log directory: `AppDirs` hard-codes `~/Library/Logs/Torchsnap` on every OS. No todo.
8. Emoji: GPUI draws Fedora's COLRv1 emoji font as nothing. Todo 01M8EWTF5R9N7EMTY3XVZXP87B.
9. Packaging: a build recipe, a Linux bundle layout, `.desktop` file, icon, a release recipe and the feed entry. No todo.
10. A way to reach Settings and Quit on GNOME, which shows no tray icon without an extension (todos 01M7H1W2BGH7N08DN985Q25S4Y, 01KMH12N6QN7N3MTE2ABQP9ZQ9). No todo.
11. Text fixes for macOS-only wording: "menu bar", "Dock", "Finder", "macOS" in the update window. Todo 01M9ATM3C8290YX8X7CW79MY5F covers Finder only.
12. Command capability on Linux: a macOS `PATH` is fixed in the code (`command.rs:1126`). Todo 01M5DN71VBN0H0AVSQT2GMDK49 (decision).

### Should have

- Clipboard service (`write_text`, `has_type`) and a Wayland-native clipboard watcher. Todo 01KPV8Y2MB5HT7SP63DGEY3NHG for the watcher, none for the service.
- Login item (autostart through an XDG autostart entry or the Background portal). No todo.
- System commands (lock, suspend, restart, shut down, log out). Todo 01M5Q6BWVG919KRWNQXR2T033N.
- System settings panes. Todo 01M5Q6BWT7QFZP9T6ZYMS7VBYF.
- Key capture for the shortcut recorder (`KeyCapture`, unsupported). Part of todo 01M7H1W2BGH7N08DN985Q25S4Y.
- `.torchsnap` file type registration. Todos 01M399736658AFGK6XV4AB68WR and 01M399736658AFGK6XV4AB68WS.
- Update check that only notifies (see section 3). Todo 01KMH1AH0J1C2CX7PA39RMP7K0.
- CI job that builds the app on Linux. Todo 01KMH1WKMSRENPK98DBKHCQ3CC.
- Visual assets for Linux (icon packaging). Todo 01KMH1H2B95JVTFK76HWYD80KE.
- Tray through StatusNotifierItem for desktops that show it (KDE, GNOME with the extension). Todo 01M7H1W2BGH7N08DN985Q25S4Y (scope list).
- Awake gadget: its only backend is Amphetamine (`gadgets/awake/src/tests.rs:37-39`), so the bundled gadget has nothing to do on Linux. No todo.

### Later

- Self-update on Linux (AppImage first). Todo 01KMH1AH0J1C2CX7PA39RMP7K0.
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
| Global shortcut (`Hotkeys`) | `hotkeys.rs` over `global-hotkey` 0.8 | Unsupported. `global-hotkey` on Linux is X11 only (todo 01KPV9HWX9RS2HRDBJCVH1YPWP) | GNOME: GlobalShortcuts portal through `ashpd`, hold the session, read back the negotiated trigger, hide the recorder in settings. Step 2: KDE implements the same portal (todo). XFCE and X11 sessions: `global-hotkey` X11 grab. labwc: no portal interface (todo), needs a keybind calling the control socket | L | 01KPV9HWX9RS2HRDBJCVH1YPWP |
| Key capture (`KeyCapture`) | `key_capture.rs` | Unsupported. `accelerator_name` is a stub returning `None` (`shell/key_source.rs:105`) | Name table for Linux key codes. Pointless on Wayland if the portal owns the binding | S | 01M7H1W2BGH7N08DN985Q25S4Y |
| Tray (`Tray`) | `tray.rs` over `tray-icon` and `muda` | Unsupported. The crates sit in the macOS dependency table (`torchsnap-platform/Cargo.toml`) and need GTK on Linux | StatusNotifierItem, a Linux icon (the macOS one is a template mask, `app/src/tray.rs` `ICON_PNG`). GNOME: no tray without the AppIndicator extension, so the app needs another way to reach Settings and Quit. Step 2: KDE shows SNI natively; XFCE needs a tray plugin | M | 01M7H1W2BGH7N08DN985Q25S4Y |
| App discovery (`AppDiscovery`) | `app_discovery.rs`: `mdfind`, polled every 5 minutes (`builtin-gadgets/src/app_launcher.rs:11`) | Unsupported | Read `.desktop` files from the XDG data dirs (`DiscoveredApp` has name, path, `bundle_id`, `lib.rs:326`). Live updates: inotify on the dirs. Same on every desktop | M | none (macOS twin: 01KXJEARRC1FX4NBDDXZAGVQ0P) |
| Icons (`Icons`) | `icons.rs`: NSWorkspace | Unsupported | Icon theme lookup by `Icon=` name. The trait takes a path (`file_icon_png`), so themed names need a trait change (todo 01M5Q6BWT7QFZP9T6ZYMS7VBYF). Theme differs per desktop | M | 01M5Q6BWT7QFZP9T6ZYMS7VBYF |
| Launching apps | `Opener::open_path` on the `.app` | Unsupported | Launch a `.desktop` entry (`gio launch` or the portal). `bundle_id` used by the App Launcher (`app_launcher.rs:381`) needs a Linux meaning (desktop file id) | M | none |
| Opener (`Opener`) | `opener.rs`: `open(1)` | Unsupported | URL and path: `xdg-open` or the OpenURI portal (GPUI already builds `ashpd` with `open_uri`, `gpui_platform_linux/Cargo.toml:91-100`). Reveal: FileManager1 D-Bus or the portal `OpenDirectory`. File manager differs per desktop | M | none (see 01KWH4J9BPTRAYF451YZD2145N for the root-constraint rules the Opener must keep) |
| Clipboard write (`Clipboard`) | `clipboard.rs`: NSPasteboard | Unsupported | `write_text` and `has_type` (concealed type check) for X11 and Wayland | M | none |
| Clipboard watch (gadget) | `clipboard-rs` 0.3 (`builtin-gadgets/Cargo.toml:24`) | Works only through XWayland (todo 01KPV8Y2MB5HT7SP63DGEY3NHG); fails without a reachable X server (`clipboard/mod.rs:157`) | `wl-clipboard-rs` or data-control, with fallback. Needs data-control protocol on the compositor, unverified for Mutter (todo) | M | 01KPV8Y2MB5HT7SP63DGEY3NHG |
| Login item (`LoginItem`) | `login_item.rs` | Unsupported | XDG autostart file or Background portal. Same on every desktop | S | none |
| System appearance (`SystemAppearance`) | `appearance.rs`: Reduce Motion | Answers `false`, never changes (`unsupported/appearance.rs`) | Read `org.gnome.desktop.interface enable-animations` or the portal setting. GPUI already reads the portal color scheme (`xdg_desktop_portal.rs:225`) | S | none |
| Single instance (`SingleInstance`) | `single_instance.rs`: socket in the user temp dir | `guard()` returns `None` (`app/src/single_instance.rs:129-132`), the trait refuses | Socket in `$XDG_RUNTIME_DIR`, forwarding of args, peer uid check. Snap and Flatpak would block it (todo 01M399736658AFGK6XV4AB68WR) | M | partly 01KWH4J9BPTRAYF451YZD2145V |
| Control socket | `process_control_socket`, `prepare_socket_dir` | In the data dir `~/.local/share/app.torchsnap` (`control_host.rs:114-126,251-259`) | Move to `$XDG_RUNTIME_DIR` or accept the data dir (decision in the todo) and update `docs/control-api.md`, which names the macOS path | S | 01KWH4J9BPTRAYF451YZD2145V |
| Resources (`Resources`) | `resources.rs`: `Contents/Resources`, `TORCHSNAP_RESOURCE_DIR`, debug checkout | Returns `None`; release builds have no checkout fallback (`macos/resources.rs`, `checkout_root`) | Linux layout (for example `share/torchsnap` next to `bin/`) and its lookup | S | none |
| Bundle installer (`BundleInstaller`) | `bundle.rs`: atomic swap of the `.app` | Unsupported | Not needed if the first release only notifies (section 3) | L | 01KMH1AH0J1C2CX7PA39RMP7K0 |
| Alerts (`Alerts`) | `alerts.rs`: NSAlert | Unsupported | A GPUI window or a portal dialog for start failures. Without it a failed start is silent | S | none |
| Scripts (`Scripts`), `ApplicationLookup` | AppleScript, bundle id lookup | Unsupported | `run_apple_script` only serves macOS system commands; drop or leave. Lookup by desktop id if a gadget needs it | S | none |
| `SystemInfo` | `system.rs` | `locale` none, `os_version` unsupported | Locale from the environment, kernel or distro version only if the feed needs it | S | none |
| System commands gadget | `system_commands/macos_commands/` | Registers with no commands (`system_commands/mod.rs:78-80`) | `loginctl lock-session`, `systemctl suspend`, restart, power off, log-out per desktop. GNOME first; KDE, XFCE use other session commands (todo). Remove the `expect(dead_code)` at `mod.rs:121` | M | 01M5Q6BWVG919KRWNQXR2T033N |
| Settings panes | `settings_discovery.rs` | Unsupported | `.desktop` files of the panels, GNOME first; KDE `systemsettings`, `kcmshell6` later (todo) | M | 01M5Q6BWT7QFZP9T6ZYMS7VBYF |
| Command confinement | `COMMAND_PATH` has `/opt/homebrew/bin` (`gadget-services/src/caps/command.rs:1126`), `DYLD_*`, `__CF_USER_TEXT_ENCODING` | Same values on Linux | Linux constants or switch the capability off. The bundled gadgets that need it were not checked | S to M | 01M5DN71VBN0H0AVSQT2GMDK49 |
| Download provenance | `provenance.rs:67` reads the quarantine xattr | Returns `None` (`provenance.rs:108`) | Optional: `user.xdg.origin.url` | S | none |
| Fonts and emoji | embedded Inter and Geist Mono (`packaging/macos/resources.manifest`) | Text works; COLRv1-only emoji font draws as empty space (todo 01M8EWTF5R9N7EMTY3XVZXP87B) | Ship the bitmap Noto Color Emoji (10.7 MB, OFL-1.1) or fix COLRv1 in GPUI | M | 01M8EWTF5R9N7EMTY3XVZXP87B |
| Paths and logs | `dirs` crate; log in `~/Library/Logs/Torchsnap` | Data `~/.local/share/app.torchsnap` (todo 01KWH4J9BPTRAYF451YZD2145V). Log dir is the macOS string on Linux (`torchsnap-base/src/app_dirs.rs:81`) | `~/.local/state/torchsnap` or `$XDG_STATE_HOME`. Fix the doc comment at `file_log.rs:5`; `paths.rs:117-120` already treats `/Library/` as foreign | S | none |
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

1. A `bundle`-like recipe for Linux and a layout, plus a Linux `Resources` lookup. Files: the same resource list without `.icns` and `Assets.car`; an SVG or PNG icon set (`assets/app-icon/snappy-emblem-flat.svg` is the likely candidate, not final, todo 01KMH1H2B95JVTFK76HWYD80KE), a `.desktop` file, a MIME XML.
2. Build environment. This machine is Fedora (`Linux 7.2 fc45`); the Tauri build was verified on Fedora 43 (todo 01M7H1W2BGH7N08DN985Q25S4Y). GPUI's wgpu renderer builds Vulkan and GLES backends (`gpui_renderer_wgpu-0.3.0/Cargo.toml:167-173`), so users need a working GPU driver. The glibc a release links against is set by the build machine; a container on the oldest supported distro fixes it (my recommendation, not in the repo).
3. `verify-bundle`, `bundle-app`, `fullcycle` (its last step `bundle-smoke` fails on Linux, todo 01M7H1W2BGH7N08DN985Q25S4Y) need Linux variants, and the `just` recipes need platform gating (todo 01M9076G6Z74M9XNGHZAR0T2T7 reworks them).
4. Licences: `tools/generate-licences` and `packaging/licences/about.toml` already cover the shipped crates; check that the Linux target adds no crate outside the accepted list (GPUI's Linux backends pull wayland, x11rb, ashpd, wgpu). `THIRD-PARTY-NOTICES` and the emoji font (OFL-1.1) travel with the package.
5. Signing: macOS signing and notarisation do not apply. The update archive signature does. A package signature (deb, rpm, AppImage) would be new.
6. Update feed: add a `linux-x86_64` platform entry (and `aarch64` if built), a Linux archive name in `tools/release-feed`, and a Linux `BundleInstaller` or a notify-only path. Until then the update window reports "not running from an app bundle and cannot update itself. Download the new version instead." (`torchsnap-updates/src/location.rs`, `NotInBundle`).
7. Gadget API snapshot (`just api-snapshot`) and `release-check-version` are platform independent.
8. Architectures: macOS ships arm64 only (CLAUDE.md). Whether Linux ships x86_64, aarch64 or both is open. The 2026-10 testbed used Raspberry Pi OS arm64 (todo 01M7H1W2BGH7N08DN985Q25S4Y).

Format facts from the todos: only an AppImage can be replaced in place by an own updater; deb, rpm and Flatpak are updated by their package managers (todo 01KMH1AH0J1C2CX7PA39RMP7K0). deb and rpm register the file type system-wide, AppImage needs runtime registration (todos 01M399736658AFGK6XV4AB68WR/WS). Snap and Flatpak block the single-instance endpoint unless the manifest declares it (todo WR).

Lessons from `origin/linux-testbed` that still apply:

- GNOME's screen shield can come up on its own and break Shell-driven tests (testbed todo text, now in todo 01M7H1W2BGH7N08DN985Q25S4Y).
- GNOME shows no tray without the AppIndicator extension (todo 01M7H1W2BGH7N08DN985Q25S4Y).
- A first start leaves memory behind that glibc arenas may hold (todo 01M9EFSZX21E1YGTBWW43YCAHW).
- Not applicable: the branch's ADR 0073 (WebKitGTK image cache) and ADR 0074 (shrink the mapped window before hiding) and `docs/research/linux-launcher-memory.md` measure a WebKitGTK webview, which the GPUI app does not have. Their numbers do not carry over. The main branch uses ADR numbers 73 and 74 for other decisions.
- `docs/Howto-test-on-a-raspberry-pi.md` (branch) holds GNOME provisioning, remote clipboard and tray steps that may help to set up a GNOME test machine.

## 4. Todo review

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

## 5. Proposed new todos

Not filed.

1. "Implement app discovery and icons from .desktop files on Linux", kind feature, component platform. `AppDiscovery`, `Icons` and the desktop id for `bundle_id`, with inotify for live updates (GNOME first).
2. "Open links, paths and reveal in the file manager on Linux", kind feature, component platform. `Opener` through `xdg-open` or the portals, keeping the root-constraint rules of 01KWH4J9BPTRAYF451YZD2145N.
3. "Resolve the resource directory and the compile helper in a Linux install layout", kind feature, component platform. Linux `Resources` and where `Helper::bundled` finds the helper (`helper/program.rs:49`).
4. "Guard the single instance on Linux and forward the launch", kind feature, component platform. Linux `SingleInstance` in `$XDG_RUNTIME_DIR`, second launch opens Settings.
5. "Write the log file below the XDG state directory on Linux", kind bug, component backend. `app_dirs.rs:81` uses `~/Library/Logs` on every OS.
6. "Write the Linux clipboard service and the login item", kind feature, component platform. `Clipboard::write_text`, `has_type`, XDG autostart.
7. "Build, bundle and verify a Linux release", kind feature, component project. Bundle recipe, layout, `.desktop`, icon, MIME XML, `release-build` for Linux, feed key, `verify-bundle` variant.
8. "Show the macOS-only wording per platform", kind improvement, component ui. Menu bar, Dock, `needs_macos`, hide "Show in Dock" without a Dock. Sibling of 01M9ATM3C8290YX8X7CW79MY5F.
9. "Decide what the Awake gadget does on Linux", kind investigation, component gadgets, `needs-discussion`. Its only backend is Amphetamine; options are hiding it, `systemd-inhibit` or the portal Inhibit.
10. "Implement the StatusNotifierItem tray on Linux", kind feature, component platform. Split from the build todo (step 2 desktops, and GNOME with the extension). Needs the choice of how GNOME users reach Settings and Quit.
11. "Show where Settings and Quit are on a desktop without a tray", kind investigation, component ui, `needs-discussion`. Decision in section 6, point 4.

## 6. Decisions for Jakob

1. Distributions and desktops. Recommendation: Fedora (the one the Tauri build was verified on, todo 01M7H1W2BGH7N08DN985Q25S4Y) and Ubuntu LTS as first targets, because both ship GNOME on Wayland. Promise KDE Plasma and XFCE only at step 2. Raspberry Pi OS stays a test machine.
2. Wayland and X11. GPUI ships both backends (`gpui_platform_linux/Cargo.toml:32-35`). Recommendation: Wayland first, X11 working but without any extra work in step 1. The shortcut and the launcher placement are where X11 and Wayland diverge, so XFCE belongs to step 2.
3. Global shortcut on GNOME. Recommendation: the GlobalShortcuts portal as in the todo, and the documented control-socket keybinding as fallback. Reason: `global-hotkey` does not reach Wayland-native windows (todo 01KPV9HWX9RS2HRDBJCVH1YPWP).
4. Reaching Settings and Quit on GNOME (no tray by default). Recommendation: make a second launch from the app grid open Settings, which needs the Linux single-instance guard, and ship the SNI tray in step 2. Needs your decision because the product is "a launcher that lives in your menu bar" (`welcome/pages.rs:44`).
5. Package format. Recommendation: AppImage plus a tarball of the same layout for the first release. Reason: an AppImage is the only format the own updater can replace in place (todo 01KMH1AH0J1C2CX7PA39RMP7K0), and it avoids a package repository. deb and rpm follow once the file type and update-notify paths exist. Flatpak last: sandboxing conflicts with host app discovery and the socket (todo 01M399736658AFGK6XV4AB68WR for the socket; the discovery conflict is my reading, not checked).
6. Updates in the first release. Recommendation: check and notify with a download link, no in-app install. Reason: the Linux `BundleInstaller` is a large piece (section 2) and the first release can send the user to the download page (existing `NotInBundle` message).
7. Architectures. Recommendation: x86_64 first, aarch64 when a build machine exists. macOS ships arm64 only (CLAUDE.md), so this is a new choice.
8. Where releases are built. Recommendation: locally on a Linux machine inside a container with the oldest supported distro, keeping "never from CI" (ADR 0024) and adding a Linux build job to CI only for compile checks (todo 01KMH1WKMSRENPK98DBKHCQ3CC).
9. Emoji. Recommendation: ship the bitmap Noto Color Emoji and register it at start, as the screenshot harness already does. Cost 10.7 MB and an OFL-1.1 notice (todo 01M8EWTF5R9N7EMTY3XVZXP87B). It works the same on every desktop, and a COLRv1 fix upstream can replace it later.
10. Command capability. Recommendation: give Linux its own `COMMAND_PATH` and locale keys (small) instead of disabling the capability, after checking which bundled or installed gadgets use it. The check is open; none of the seven bundled manifests was inspected for `command`.
11. Minimum versions. The repo names none for Linux. Evidence: `openat2` needs Linux 5.6 but falls back (`torchsnap-base/src/fs_read.rs:125`). Recommendation: pick the minimum from the oldest supported distro (decision 1) and record it as an ADR next to ADR 0065 (macOS 12).
12. Awake gadget on Linux (new todo 9): hide it or implement a backend.
