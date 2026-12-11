---
title: "Install updates in place on Windows"
kind: feature
component: platform
status: needs-discussion
horizon: someday
origin: implementation
tags: [windows]
---
# Install updates in place on Windows

Torchsnap updates itself on macOS through an own client of the feed at `https://torchsnap.app/updates/latest.json` (ADR 0025). The feed carries one platform entry, `darwin-aarch64`, and the engine is macOS only: it tries darwin keys in `crates/torchsnap-updates/src/feed.rs`, and `crates/torchsnap-platform/src/unsupported/bundle.rs` refuses the install. This todo was split from the Linux one on 2026-12-11 and holds what was found about Windows while building the macOS updater.

## What Windows lacks

- A `BundleInstaller` (`crates/torchsnap-platform/src/lib.rs`) for Windows, and a package format first. MSI and NSIS installers offer install modes (`passive`, `basicUi`, `quiet`) that a Windows installer would have to choose from.
- Feed keys for Windows in `feed.rs`, and a Windows entry in `release.json`, which `tools/release-feed` writes and which takes more `platforms` entries.
- A Windows archive name in `tools/release-feed`, and a Windows build in `just release-build`, which builds and checks the macOS archive only.
- `updates::location` knows only macOS places that cannot be updated (a mounted DMG, App Translocation).

## Open questions

- Which package format Windows gets (see the packaging todo), since it decides what an in-place install can replace.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
