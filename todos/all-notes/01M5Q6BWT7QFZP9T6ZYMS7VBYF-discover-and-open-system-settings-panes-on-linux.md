---
title: "Discover and open system settings panes on Linux"
kind: feature
component: platform
status: blocked
origin: implementation
tags: [linux]
---
# Discover and open system settings panes on Linux

The system-preferences gadget lists and opens the system's settings panes on macOS. On Linux it registers but shows nothing: the `unsupported` backend of `SettingsDiscovery` (`crates/torchsnap-platform/src/unsupported/settings_discovery.rs`) answers `panes` with `PlatformError::Unsupported`, so no pane is listed or opened. Found on 2026-10-24 while analysing the warnings of the Linux build, then reread against the GPUI platform crate on 2026-11-16.

## Proposal

The seam is in place. `SettingsDiscovery::panes()` returns `SettingsPane` values (`crates/torchsnap-platform/src/lib.rs`) with an `id`, a `name`, a `url` that `Opener::open_url` opens, and a `bundle` path from which `Icons::file_icon_png` draws the icon. The app adapter `PlatformPanes` (`crates/torchsnap-app/src/adapters/discovery.rs`) maps them onto core's `SettingsDiscovery` and keeps the URL of each listed pane, so the gadget opens a pane through its opener capability without any `cfg`. What remains is the Linux implementation, GNOME first (the order of the Linux support plan: GNOME, labwc, X11, KDE):

- A Linux module of `torchsnap-platform` next to `macos/`, with a `panes` that reads the settings panels' `.desktop` files. `SettingsPane::id` is the `.desktop` file path on Linux, as core's documentation already says.
- An icon for each pane. A `.desktop` file names its icon in `Icon=`, which resolves through the icon theme, while `Icons::file_icon_png` draws the icon of a file path. The Linux `Icons` implementation has to understand what `bundle` carries, or the trait needs a themed-icon call. That is an API change to propose, not to work around.
- A way to open the pane. `url` fits macOS. If a Linux pane opens through a command (`gnome-control-center <panel>`) or a `.desktop` id, `SettingsPane` needs a target that says so, and the gadget needs the matching capability request in `cap_requests` (`crates/torchsnap-builtin-gadgets/src/system_preferences.rs`). Add such a variant only when a Linux implementation uses it, since a variant only macOS builds is reported as dead code in the Linux build.

## Open questions

- Which `.desktop` files GNOME 48 ships for its panels and how they launch (`gnome-control-center <panel>`, `gio launch`, or the opener capability). Not checked on the testbed.
- KDE's counterpart (`systemsettings`, `kcmshell6`) when KDE support starts.

## Relations

- Depends on: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md); the platform module compiles off macOS today (`just check-portable`), but it cannot be tried before the app runs on Linux
