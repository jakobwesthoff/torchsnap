---
title: "Discover and launch apps and read their icons from .desktop files on Linux"
kind: feature
component: platform
origin: discussion
---
# Discover and launch apps and read their icons from .desktop files on Linux

The App Launcher lists, starts and draws apps through `AppDiscovery`, `Icons` and `Opener::open_path`. On Linux all three answer `PlatformError::Unsupported` (`crates/torchsnap-platform/src/unsupported/`), so the launcher finds no app. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`). GNOME on Wayland first. Discovery reads files and is the same on every desktop, while the icon theme differs per desktop.

## Goal

Apps from the `.desktop` files in the XDG data directories show up in the launcher with name and icon, and Enter starts them.

## Proposal

- A Linux module of `torchsnap-platform` next to `macos/` that reads the `.desktop` files into `DiscoveredApp` values (name, path, `bundle_id`; `crates/torchsnap-platform/src/lib.rs`).
- `bundle_id`, which the App Launcher reads in `crates/torchsnap-builtin-gadgets/src/app_launcher.rs` (around line 381), needs a Linux meaning. The desktop file id is the candidate.
- Live updates through inotify on the data directories. The macOS backend polls `mdfind` at most every five minutes, and a live replacement for it has its own todo (linked below).
- Starting an entry: `gio launch` or a portal.
- Icons: `Icon=` names an entry in the icon theme, while `Icons::file_icon_png` takes a file path. The trait needs a call for themed icon names. The todo for the settings panes has the same problem, so the trait change is decided here once for both.

## Open questions

- Which entries the launcher lists and which it hides (`NoDisplay`, `Hidden`, `OnlyShowIn`).
- Whether the desktop file id or the path identifies an app for the frecency data.

## Done when

- On the Fedora GNOME VM the launcher lists the installed apps with icons and starts one with Enter.
- The Linux twin of `app_icons_come_from_the_workspace` (`crates/torchsnap-app/src/test_support/mock_launcher_tests.rs`) exists.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Replace mdfind polling with a live NSMetadataQuery for macOS app discovery](01KXJEARRC1FX4NBDDXZAGVQ0P-replace-mdfind-polling-with-a-live-nsmetadataquery-for-macos-app.md), the macOS counterpart
- Relates to: [Discover and open system settings panes on Linux](01M5Q6BWT7QFZP9T6ZYMS7VBYF-discover-and-open-system-settings-panes-on-linux.md), the same icon trait problem
