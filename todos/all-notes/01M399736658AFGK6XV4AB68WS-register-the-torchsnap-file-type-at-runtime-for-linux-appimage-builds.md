---
title: "Register the .torchsnap file type at runtime for Linux AppImage builds"
kind: feature
component: platform
---

# Register the .torchsnap file type at runtime for Linux AppImage builds

The AppImage ships with every Linux release (ADR 160) and registers nothing on the system. It is one executable the user downloads and runs from anywhere, so nothing tells the desktop that `.torchsnap` files belong to Torchsnap, and a double click does nothing unless the user runs a helper such as Gear Lever or AppImageLauncher. The tarball does not have the problem: its `install.sh` copies the MIME type and the desktop file below `~/.local`.

## Proposal

At startup, only when running as an AppImage (the `APPIMAGE` environment variable holds the image path):

1. Write `~/.local/share/mime/packages/app.torchsnap.xml`, with the content of `packaging/linux/app.torchsnap.xml` (the type `application/vnd.torchsnap.gadget+zip`).
2. Write `~/.local/share/applications/app.torchsnap.desktop` with `Exec="<$APPIMAGE>" %F`, `MimeType=` for the gadget type (and later `x-scheme-handler/torchsnap`), and an icon copied to `~/.local/share/icons/`. `packaging/linux/app.torchsnap.desktop` is the template.
3. Run `update-mime-database ~/.local/share/mime` and `update-desktop-database ~/.local/share/applications`, then optionally `xdg-mime default app.torchsnap.desktop <mime-type>`.

## Open questions

- The AppImage moves, and the registration points at the old path. Compare the stored `Exec` path with `$APPIMAGE` on every start, and rewrite it if it changed.
- Consent and leftovers, decided 2026-09-24: registration is on by default. A settings toggle turns it off, and a "Remove desktop integration" action deletes the written files, since deleting the AppImage leaves them behind.
- Helpers. Gear Lever, appimaged and AppImageLauncher write their own desktop files. Two entries for the same app show up twice in "Open With". Detect them, or at least document it.
- Overlap with the URL scheme. Once `torchsnap://` links exist (the todo "Install gadgets from a torchsnap:// link"), their `x-scheme-handler/torchsnap` registration needs the same desktop file, so there must not be two competing ones.

## Done when

- A fresh AppImage, after its first start, opens `.torchsnap` files on double-click.
- Moving the AppImage and starting it again fixes the registration.
- The Linux install page of torchsnap-docs (`start/installing-on-linux.mdx`), which says the AppImage adds no file type, says what the app now does.
