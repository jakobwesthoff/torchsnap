---
title: "Guard the single instance on Linux and forward the launch"
kind: feature
component: platform
status: needs-discussion
origin: discussion
---
# Guard the single instance on Linux and forward the launch

On Linux `guard()` in `crates/torchsnap-app/src/single_instance.rs` returns `None` and carries a TODO for a Linux guard, so a second start runs a second app. The app side exists: a forwarded launch without paths shows the launcher (`LaunchAction::ShowLauncher`), one with paths opens them as files to install. What is missing is a Linux implementation of the `SingleInstance` trait of `torchsnap-platform` (`unsupported/single_instance.rs` refuses today). Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`).

The first Linux release has no tray. A further start of the app from the app grid is how a user gets the launcher back, so the second start has to show the launcher in front. The built-in commands "Quit Torchsnap" and "Settings" exist in `crates/torchsnap-builtin-gadgets/src/commands.rs` without a platform condition, so they are the way to Settings and Quit and need no new todo. Whether they work on Linux is checked in the launcher todo.

## Goal

A second start on Linux hands its arguments and working directory to the running instance and exits 0. The running instance shows the launcher.

## Proposal

- An endpoint (a socket) in `$XDG_RUNTIME_DIR`, with a peer uid check like the macOS one (`check_peer`).
- Bringing the launcher in front is the work of the launcher todo. This todo ends where `windows::launcher::session::show` is called.
- The macOS service (`crates/torchsnap-platform/src/macos/single_instance.rs`) is a plain Unix socket with one JSON line per launch. Only two parts are macOS-specific: the fallback directory comes from `confstr(_CS_DARWIN_USER_TEMP_DIR)`, and the peer check calls `getpeereid`. Move the socket code into a module both platforms share and keep only the location and the peer check per platform (on Linux `$XDG_RUNTIME_DIR/torchsnap/` and `SO_PEERCRED`; `sun_path` holds 108 bytes there).
- No activation token is forwarded. A launcher window mapped anew takes the focus on GNOME without one, and a custom keyboard shortcut hands none to the process it starts (GNOME VM, 2026-12-10, see the launcher todo).
- The same path can serve as the global shortcut on desktops without the GlobalShortcuts portal, or as its fallback: a custom keyboard shortcut of the desktop runs the executable, which forwards the launch, in place of the Tauri build's `socat` call to the control socket (Jakob, 2026-12-10). Whether that needs an option such as `--show` or a plain start is enough is open.

## Decisions

- 2026-12-10, Jakob: a lock file held for the whole life of the process (`File::try_lock`) decides the primary on macOS and Linux alike, in place of the probe and the takeover.
- 2026-12-10, Jakob: both sockets, the single-instance one and the control socket, and the lock live in the private short directory on every system: below `$XDG_RUNTIME_DIR` on Linux, the user temp dir on macOS, with today's fallback. The control socket leaves the data dir on macOS too.
- 2026-12-10, Jakob: before implementing, he reviews an architecture overview: what goes away, where the code lives, the names, and how the peer check is split per platform.
- 2026-12-10, Jakob, after the overview: the peer uid is a private `cfg` pair in the platform crate's shared Unix module, no trait of its own. Not the macOS user temp dir, which `dirhelper` cleans of files older than three days: macOS uses a private `run/` directory below the app data dir, Linux `$XDG_RUNTIME_DIR/app.torchsnap`. A second start without arguments does what the global shortcut does (toggle). The control crate keeps getting its path through `ControlHost` (ADR 0033). Open, asked in a follow-up: dropping the path-length fallback, and a `--show-launcher` flag for the app grid entry.
- 2026-12-10, Jakob: no path-length fallback. macOS `<app data>/run`, Linux `$XDG_RUNTIME_DIR/app.torchsnap` or, when it is unset, the macOS rule; a profile `<profile>/run`. A path over the `sun_path` limit stops the start with a clear message; the user temp dir, `/tmp`, the hashed directories and the foreign-directory checks go.
- 2026-12-10, Jakob: a plain start stays silent on every system; a flag shows the launcher, set by the Linux app grid entry and not by the autostart entry. He doubts the name `--show-launcher` while a second start toggles.

## Open questions

- The flag's meaning on a second start. Proposed: the forwarded launch carries it, so `torchsnap --show-launcher` always shows (cold or forwarded) and a plain second start toggles. `route` then has three outcomes: paths open, the flag shows, nothing toggles.

- Snap and Flatpak block the endpoint unless the manifest declares it (the file type todo for deb and rpm has the details). Not relevant for an AppImage or a tarball.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
