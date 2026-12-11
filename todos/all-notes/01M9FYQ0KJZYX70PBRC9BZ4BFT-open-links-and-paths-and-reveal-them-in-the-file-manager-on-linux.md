---
title: "Open links and paths and reveal them in the file manager on Linux"
kind: feature
component: platform
origin: discussion
---
# Open links and paths and reveal them in the file manager on Linux

The `Opener` service opens URLs and paths and reveals a path in the file manager. On macOS it calls `open(1)` (`crates/torchsnap-platform/src/macos/opener.rs`). On Linux it answers `PlatformError::Unsupported` (`crates/torchsnap-platform/src/unsupported/opener.rs`), so no gadget can open a link or a file. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`).

## Goal

A Linux `Opener`: open a URL, open a path, reveal a path in the file manager, on GNOME first.

## Proposal

- URL and path: `xdg-open` or the OpenURI portal. GPUI's Linux platform crate already builds `ashpd` with `open_uri` (`gpui_platform_linux/Cargo.toml`, lines 91 to 100 in the GPUI checkout the survey read).
- Reveal: the FileManager1 D-Bus interface or the portal `OpenDirectory`. The file manager differs per desktop.
- The opener must keep the root-constraint rules of the todo linked below, whatever that todo decides.

## Open questions

- Which of `xdg-open`, the portal and D-Bus the Linux implementation uses for each call.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [open_path and reveal_path lack a root constraint, and the open_url wildcard skips URL parsing](01KWH4J9BPTRAYF451YZD2145N-open-path-and-reveal-path-lack-a-root-constraint-and-the-open-url.md), the rules the Linux `Opener` has to follow
