---
title: "Install updates in place on Linux"
kind: feature
component: platform
horizon: someday
origin: implementation
tags: [linux]
---
# Install updates in place on Linux

Torchsnap updates itself on macOS through an own client of the feed at
`https://torchsnap.app/updates/latest.json` (ADR 0025). The first Linux
release only checks and notifies with a download link (ADR 86). Its feed has a
signed `linux-x86_64` entry that points at the AppImage (ADR 90,
`tools/release-feed`), and `crates/torchsnap-updates/src/feed.rs` reads
`linux-<arch>` keys on Linux. What is missing is the install:
`crates/torchsnap-platform/src/unsupported/bundle.rs` refuses it. The Windows
half moved to its own todo on 2026-12-11.

## Decisions

- 2026-12-10, Jakob: the first Linux release checks for updates and notifies with a download link, no install.
- 2026-12-10, Jakob: the first Linux release ships an AppImage and a tarball of the same layout.

## Revisit when

The first Linux release is out.

## Linux

- The own client has no Linux installer (`BundleInstaller` of
  `torchsnap-platform` has no Linux implementation). Only AppImages could be
  replaced in place by an updater; the tarball install and other formats
  cannot.
- Packages from `.deb`, `.rpm` or Flatpak are updated by their package
  manager, so an in-app install would be wrong there. The update window only
  notifies and links to the download page for those formats.
- The welcome window's update question would then read "tell me about
  new versions" for the package formats.

## What exists already

- The AppImage is signed with the updater key as the Linux update archive
  (`just update-archive` on Linux, `0b2bfdd0e`), so the archive an in-place
  updater would fetch is published with every release.
- `release.json` (written by `tools/release-feed`) takes more `platforms`
  entries.
- `updates::location` knows only macOS places that cannot be updated (a
  mounted DMG, App Translocation).
