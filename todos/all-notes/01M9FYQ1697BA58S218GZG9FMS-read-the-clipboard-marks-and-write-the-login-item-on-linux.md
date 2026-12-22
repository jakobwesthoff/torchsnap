---
title: "Read the clipboard marks and write the login item on Linux"
kind: feature
component: platform
status: needs-discussion
origin: discussion
---
# Read the clipboard marks and write the login item on Linux

Two platform services are missing on Linux and are not on the must-have list of the first release: `ClipboardOrigin` (the marks of the content on the clipboard, such as concealed content and Torchsnap's own paste) and `LoginItem`. Both answer `PlatformError::Unsupported` today (`crates/torchsnap-platform/src/unsupported/`). Found in the survey of 2026-12-10.

## Problem

The clipboard gadget does not run on Linux (`CLIPBOARD_PLATFORMS`, `crates/torchsnap-gadget-host/src/gadget_loader.rs`). Its watcher would take no content as concealed there without `ClipboardOrigin`, so it would record a password copied from a password manager. The marks come before the gadget runs on Linux.

KeePassXC marks a copied secret on Linux with the type `x-kde-passwordManagerHint` and the value `secret` (its `src/gui/Clipboard.cpp`, read 2026-12-22). Which other password managers set it is not checked.

## Goal

- `ClipboardOrigin` (`current`, `own_write_type`) on X11 and Wayland. The clipboard gadget's watcher is a separate service, covered by the todo linked below.
- `LoginItem` through an XDG autostart entry or the Background portal. Then `Features::login_item` becomes true in Linux's `Platform`, which brings the Launch at login row back to the General page and the welcome; until then neither reads the login item.

## Open questions

- Does the history leave out content that carries the password manager hint?
- Autostart file or Background portal. The survey names both and picks neither.

## Relations

- Relates to: [Watch Wayland clipboards natively in the clipboard gadget on Linux](01KPV8Y2MB5HT7SP63DGEY3NHG-watch-wayland-clipboards-natively-in-the-clipboard-gadget-on-linux.md), the watcher half of Linux clipboard support
