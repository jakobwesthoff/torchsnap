---
title: "Show the Torchsnap tray through StatusNotifierItem on Linux"
kind: feature
component: platform
status: needs-discussion
origin: discussion
tags: [linux]
---
# Show the Torchsnap tray through StatusNotifierItem on Linux

`LinuxTray` (`crates/torchsnap-platform/src/linux/tray.rs`, `ea21d78b3`) accepts every call and shows nothing. The macOS implementation uses `tray-icon` and `muda` (`crates/torchsnap-platform/src/macos/tray.rs`), which sit in the macOS-only dependency table of `crates/torchsnap-platform/Cargo.toml` and need GTK on Linux. Settings and Quit are launcher commands until there is a tray.

## Goal

A tray through StatusNotifierItem for desktops that show it: KDE Plasma natively, GNOME with the AppIndicator extension, XFCE with a tray plugin.

## Proposal

- A Linux tray icon. The macOS one, `assets/tray-icon/tray-icon-template.png`, is a template mask, and an AppIndicator draws raw pixels, so the mask shows as a flat shape. Candidates are `assets/snappy-tray-template-3.svg` or a coloured version of it, to be judged on light and dark top bars.
- GNOME shows no tray icon without the AppIndicator extension and `libayatana-appindicator3` at run time, and the GNOME HIG discourages persistent status icons, so whether the tray is part of the product on GNOME stays open.

## Decisions

- Decided 2026-12-10: the first Linux release has no tray, and the StatusNotifierItem tray is step 2 of the port, with KDE Plasma and XFCE.
- Decided 2026-12-26: the Linux betas from 0.18.0-beta.2 count as that release, so step 2 can start.

## Open questions

- The crates: the macOS pair with GTK, or a StatusNotifierItem implementation over D-Bus.
- Which picture the icon shows, and whether GNOME gets a tray (see Proposal).
