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

Torchsnap updates itself on macOS through an own client of the feed at `https://torchsnap.app/updates/latest.json` (ADR 0025). The feed carries the entries `darwin-aarch64` and `linux-x86_64`. The client differs per system in `UpdateTarget` (`crates/torchsnap-updates/src/target.rs`), which is `Mac` or `Linux`: only `Mac` installs, and any other system counts as `Linux`, so Windows would look for a `linux-<arch>` entry and offer the Linux tarball for download (`download_url` in `crates/torchsnap-updates/src/release_file.rs`, ADR 141). `crates/torchsnap-platform/src/unsupported/bundle.rs` refuses the install. This todo holds what was found about Windows while building the macOS updater.

## What Windows lacks

- A `BundleInstaller` (`crates/torchsnap-platform/src/lib.rs`) for Windows, and a package format first. MSI and NSIS installers offer install modes (`passive`, `basicUi`, `quiet`) that a Windows installer would have to choose from.
- A Windows variant of `UpdateTarget` with its feed key and its download address, and a Windows entry in `release.json`, which `tools/release-feed` writes and which takes more `platforms` entries.
- A Windows archive name in `tools/release-feed`, and a Windows build in the release recipes. `just release-build` builds the macOS archive and `just release-build-linux` the Linux files.
- `updates::location` knows only macOS places that cannot be updated (a mounted DMG, App Translocation).

## Open questions

- Which package format Windows gets (see the packaging todo), since it decides what an in-place install can replace.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
