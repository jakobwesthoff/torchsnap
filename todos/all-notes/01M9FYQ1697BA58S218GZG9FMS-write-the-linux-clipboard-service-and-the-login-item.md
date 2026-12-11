---
title: "Write the Linux clipboard service and the login item"
kind: feature
component: platform
origin: discussion
---
# Write the Linux clipboard service and the login item

Two platform services are missing on Linux and are not on the must-have list of the first release: `Clipboard` (`write_text`, and `has_type` for the concealed-type check) and `LoginItem`. Both answer `PlatformError::Unsupported` today (`crates/torchsnap-platform/src/unsupported/`). Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`).

## Goal

- `Clipboard::write_text` and `has_type` on X11 and Wayland. The clipboard gadget's watcher is a separate service, covered by the todo linked below.
- `LoginItem` through an XDG autostart entry or the Background portal. Then `Features::login_item` becomes true in Linux's `Platform`, which brings the Launch at login row back to the General page and the welcome; until then neither reads the login item.

## Open questions

- Autostart file or Background portal. The survey names both and picks neither.

## Relations

- Relates to: [Watch Wayland clipboards natively in the clipboard gadget on Linux](01KPV8Y2MB5HT7SP63DGEY3NHG-watch-wayland-clipboards-natively-in-the-clipboard-gadget-on-linux.md), the watcher half of Linux clipboard support
