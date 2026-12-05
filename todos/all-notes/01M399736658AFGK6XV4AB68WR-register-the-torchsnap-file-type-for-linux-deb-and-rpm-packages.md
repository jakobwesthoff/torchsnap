---
title: "Register the .torchsnap file type for Linux deb and rpm packages"
kind: feature
component: platform
status: blocked
---

# Register the .torchsnap file type for Linux deb and rpm packages

Opening a `.torchsnap` file in the file manager should hand it to Torchsnap,
as it already does on macOS (ADR 0052, `CFBundleDocumentTypes` and the exported
type in `packaging/macos/Info.plist.in`). On Linux nothing exists yet: there is
no deb, rpm or AppImage packaging for the GPUI app (the Tauri bundler that was
meant to produce them is gone), and `torchsnap-docs/src/content/docs/start/installation.mdx`
lists them as planned. This todo is what a Linux package has to carry for the
file type once the packaging exists.

## What a package needs

Checked against the Tauri bundler source (`crates/tauri-bundler/src/bundle/linux/freedesktop/mod.rs`
on `tauri-apps/tauri` `dev`, 2026-09-24), which shows what a `.desktop` file
generator does and does not write:

- `MimeType=` in the `.desktop` file names the MIME type of the association.
- Nobody writes a shared-mime-info XML for the app. Without one the system
  does not know that `*.torchsnap` has our MIME type, so the `MimeType=` line
  never matches anything. The package has to ship the XML itself.

## What to add

- A shared-mime-info file, e.g. `app.torchsnap.xml`, installed to
  `/usr/share/mime/packages/`:

  ```xml
  <mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
    <mime-type type="application/vnd.torchsnap.gadget+zip">
      <comment>Torchsnap gadget</comment>
      <glob pattern="*.torchsnap"/>
    </mime-type>
  </mime-info>
  ```

  Decided 2026-09-24: no `<sub-class-of type="application/zip"/>`, matching
  `public.data` on macOS, while the name keeps `+zip`. shared-mime-info may
  still treat a `+zip` type as a zip. Check whether archive managers then
  offer to open `.torchsnap` files, and accept it if they do.
- Ship it in the deb and rpm payload. How depends on the packaging tool
  that gets chosen for Linux; that decision is part of the Linux packaging.
- Refresh caches with `update-mime-database /usr/share/mime` and
  `update-desktop-database` in the post-install and post-remove scripts.
  Debian-based distros often run these through dpkg triggers already, so the
  scripts may be unnecessary. Verify on a target distro before adding them.
- Check the `Exec=` line. The desktop file must pass files with `%F` or `%f`,
  or the file manager starts the app without the path.

## Receiving files

Paths arrive in argv, and on an already running instance through the
`SingleInstance` trait of `crates/torchsnap-platform` (`ForwardedLaunch`,
delivered through `PlatformSinks::on_launch`). `archive_path` in
`crates/torchsnap-core/src/gadget_install/intake.rs` turns an argument into
an archive path with `InstallOrigin::CommandLine`. Both are in place for
macOS. The Linux implementation of `SingleInstance` does not exist yet, and
snap and flatpak block its endpoint unless the package manifest declares it.

## Not covered here

- AppImage gets no install step, so nothing registers the type. The
  separate todo on runtime registration for AppImage builds covers it.
- Flatpak declares MIME types and the DBus name in its own manifest. Handle
  it if Flatpak ever becomes a target.

## Testing

- `xdg-mime query filetype some.torchsnap` returns our MIME type.
- `xdg-mime query default application/vnd.torchsnap.gadget+zip` returns
  Torchsnap's desktop file.
- `gio open some.torchsnap` with the app stopped and with it running.
- Double-click in at least GNOME Files and KDE Dolphin.

## Relations

- Depends on: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md)
- Blocked by: Linux packaging. No deb, rpm or AppImage config exists yet.
- Relates to: [Make the launcher display work on Linux](01KMH12N6QN7N3MTE2ABQP9ZQ9-make-the-launcher-display-work-on-linux.md), decides whether Linux ships at all
- Relates to: [Use a dedicated tray icon asset on Linux](01KPV78TC2NCYNRZ1W4XFRSCSX-use-a-dedicated-tray-icon-asset-on-linux.md), decides whether Linux ships at all
- Relates to: [Register the global shortcut on Wayland through the GlobalShortcuts portal](01KPV9HWX9RS2HRDBJCVH1YPWP-register-the-global-shortcut-on-wayland-through-the-globalshortcuts.md), decides whether Linux ships at all
