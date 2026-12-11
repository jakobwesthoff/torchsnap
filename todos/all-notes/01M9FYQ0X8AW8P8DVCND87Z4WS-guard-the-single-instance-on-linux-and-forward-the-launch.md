---
title: "Guard the single instance on Linux and forward the launch"
kind: feature
component: platform
origin: discussion
---
# Guard the single instance on Linux and forward the launch

On Linux `guard()` in `crates/torchsnap-app/src/single_instance.rs` returns `None` and carries a TODO for a Linux guard, so a second start runs a second app. The app side exists: a forwarded launch without paths shows the launcher (`LaunchAction::ShowLauncher`), one with paths opens them as files to install. What is missing is a Linux implementation of the `SingleInstance` trait of `torchsnap-platform` (`unsupported/single_instance.rs` refuses today). Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`).

The first Linux release has no tray. A further start of the app from the app grid is how a user gets the launcher back, so the second start has to show the launcher in front. The built-in commands "Quit Torchsnap" and "Settings" exist in `crates/torchsnap-builtin-gadgets/src/commands.rs` without a platform condition, so they are the way to Settings and Quit and need no new todo. Whether they work on Linux is checked in the launcher todo.

## Goal

A second start on Linux hands its arguments and working directory to the running instance and exits 0. The running instance shows the launcher.

## Proposal

- An endpoint (a socket) in `$XDG_RUNTIME_DIR`, with a peer uid check like the macOS one (`check_peer`).
- The control socket's Linux location is the same question, so the todo linked below decides both together.
- Bringing the launcher in front is the work of the launcher todo. This todo ends where `windows::launcher::session::show` is called.

## Open questions

- Snap and Flatpak block the endpoint unless the manifest declares it (the file type todo for deb and rpm has the details). Not relevant for an AppImage or a tarball.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Decide the control socket's Linux location and the control API's authentication](01KWH4J9BPTRAYF451YZD2145V-decide-the-control-sockets-linux-location-and-the-control-apis.md), the location of both sockets is one decision
