---
title: "Register the .torchsnap file type for Linux deb and rpm packages"
kind: feature
component: platform
horizon: someday
---

# Register the .torchsnap file type for Linux deb and rpm packages

Opening a `.torchsnap` file in the file manager hands it to Torchsnap on macOS (ADR 0018) and in the Linux tarball install. The first Linux release ships an AppImage and a tarball only (ADR 90). The tarball's `install.sh` copies `packaging/linux/app.torchsnap.xml` (the shared-mime-info type `application/vnd.torchsnap.gadget+zip` for `*.torchsnap`) and `packaging/linux/app.torchsnap.desktop` (`MimeType=` and `Exec=torchsnap %F`) below `~/.local` and refreshes the MIME database. A deb or rpm would carry the same two files system-wide. No deb or rpm is built, so this todo is what such a package has to add.

## What a package needs

- The XML in `/usr/share/mime/packages/` and the desktop file in `/usr/share/applications/`, taken from `packaging/linux/` as the tarball does. How depends on the packaging tool that gets chosen for deb and rpm.
- `Exec=` has to pass the file with `%F` or `%f`. The desktop file of `packaging/linux/` does.
- Refreshing the caches with `update-mime-database /usr/share/mime` and `update-desktop-database` in the post-install and post-remove scripts. Debian-based distributions often run these through dpkg triggers already, so the scripts may be unnecessary. Verify on a target distribution before adding them.
- The `Exec=` path has to be the installed executable, as `install.sh` writes it for the tarball.

Decided 2026-09-24: the XML has no `<sub-class-of type="application/zip"/>`, matching `public.data` on macOS, while the name keeps `+zip`. shared-mime-info may still treat a `+zip` type as a zip. Check whether archive managers then offer to open `.torchsnap` files, and accept it if they do.

## Receiving files

Paths arrive in argv, and on an already running instance through `SingleInstance` (`ForwardedLaunch`, delivered through `PlatformSinks::on_launch`). The Linux implementation is the shared `unix/single_instance.rs` (ADR 79). Snap and Flatpak block its socket unless the package manifest declares it. Flatpak declares MIME types and the DBus name in its own manifest and is its own piece of work.

## Testing

- `xdg-mime query filetype some.torchsnap` returns the MIME type.
- `xdg-mime query default application/vnd.torchsnap.gadget+zip` returns Torchsnap's desktop file.
- `gio open some.torchsnap` with the app stopped and with it running.
- Double-click in at least GNOME Files and KDE Dolphin.

## Revisit when

A deb or rpm joins the Linux release files.
