---
title: "Let the shortcut skip the AppImage mount while Torchsnap runs"
kind: improvement
component: platform
status: needs-discussion
horizon: someday
origin: discussion
tags: [linux, performance]
---
# Let the shortcut skip the AppImage mount while Torchsnap runs

An idea from the review of the Linux install docs (2026-12-11), kept for later. With the AppImage, every press of the desktop shortcut starts the AppImage again: its runtime mounts the squashfs via FUSE, starts `torchsnap`, which hands the toggle to the running instance and exits. The mount makes each toggle slower than with the tarball install, which runs `~/.local/bin/torchsnap` directly. A first measurement in the GNOME VM (software rendering, screenshot polling included) gave medians of about 195 ms with the AppImage and 93 ms with the tarball.

## The idea

While Torchsnap runs from the AppImage, its executable already sits in a mounted tree. The shortcut could run that executable directly and skip the second mount. The mount point is not stable: the AppImage runtime creates a new `/tmp/.mount_<name><random>` directory per start, and it exists only while the running instance lives. A sketch: when Torchsnap starts from an AppImage (`APPIMAGE` and `APPDIR` set), it creates a link at a fixed path (for example below the state directory `~/.local/state/app.torchsnap/`) to `$APPDIR/usr/bin/torchsnap`, removes it on quit, and the docs tell AppImage users to bind the shortcut to that link.

## Problems to settle

- Without a running Torchsnap the link is gone, so the shortcut no longer starts Torchsnap, unlike today. A wrapper that falls back to the AppImage would need the AppImage's path and adds another file to keep in sync.
- After a crash the link points into a mount that no longer exists.
- The tarball install already gives the fast path without any of this; the install docs point users who notice the delay there.

## Decisions

- 2026-12-11, Jakob: not offered for the first Linux release; keep it as an idea.

## Revisit when

Users of the AppImage report the shortcut as slow, or the AppImage becomes the main way Torchsnap is installed on Linux.
