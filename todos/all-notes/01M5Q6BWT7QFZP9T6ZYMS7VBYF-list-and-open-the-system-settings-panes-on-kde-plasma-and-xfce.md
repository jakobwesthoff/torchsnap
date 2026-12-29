---
title: "List and open the system settings panes on KDE Plasma and XFCE"
kind: feature
component: platform
origin: implementation
tags: [linux]
---
# List and open the system settings panes on KDE Plasma and XFCE

The System Settings gadget lists and opens GNOME's settings panes on Linux, but no pane of another desktop. `DesktopPanes` (`crates/torchsnap-platform/src/linux/entries/panes.rs`) takes the `.desktop` entries whose `Categories` hold `X-GNOME-Settings-Panel` and opens one by launching its file through `AppLauncher`. KDE Plasma and XFCE ship their settings in other forms, so their sessions list nothing. Narrowed on 2026-12-11, when the GNOME part landed.

## Proposal

- KDE Plasma: the System Settings modules (KCMs). Find out how Plasma 6 lists them (`.desktop` files or JSON metadata of the plugins) and whether `systemsettings <module>` or `kcmshell6 <module>` opens one.
- XFCE: the settings dialogs are ordinary `.desktop` entries in the `X-XFCE-SettingsDialog` category (to check), which `DesktopPanes` could take with a second category.
- Each desktop goes into `DesktopPanes` as another filter over the same scan, chosen through the session's desktops (`LinuxSession::desktops`). `SettingsPane::id` stays the desktop file ID where the pane is a `.desktop` entry.
- The pane icons come through `Icons::file_icon` like GNOME's; a `-symbolic` icon is drawn in the text colour.

## Open questions

- How a KCM without a `.desktop` file gets an id and opens: `DesktopPanes` opens a pane by starting its `SettingsPane::icon_source`, the `.desktop` file.
