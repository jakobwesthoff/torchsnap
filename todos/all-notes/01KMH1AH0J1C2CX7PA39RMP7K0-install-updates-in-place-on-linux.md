---
title: "Install updates in place on Linux"
kind: feature
component: platform
status: needs-discussion
origin: implementation
tags: [linux]
---
# Install updates in place on Linux

Torchsnap updates itself on macOS through an own client of the feed at
`https://torchsnap.app/updates/latest.json` (ADR 0025). On Linux it only
checks, and offers the download of the release file that fits the install
(ADR 141). The feed has a
signed `linux-x86_64` entry that points at the AppImage (ADR 70,
`tools/release-feed`), and the client reads it (`UpdateTarget::Linux` in
`crates/torchsnap-updates/src/target.rs`). What is missing is the install:
`UpdateTarget::installs` is false on Linux, and
`crates/torchsnap-platform/src/unsupported/bundle.rs` refuses it. The
Windows half is a todo of its own.

## Decisions

- 2026-12-10: the first Linux release checks for updates and notifies with a download link, no install.
- 2026-12-10: the first Linux release ships an AppImage and a tarball of the same layout.
- 2026-12-26: the Linux betas from 0.18.0-beta.2 count as the first Linux release, so this is no longer parked.

## Open questions

- How the installer finds the AppImage it runs from, replaces it and starts the new one, and what it does when the file cannot be written.
- What the tarball install gets: only the notice, as today, or an update of its own.

## Linux

- The own client has no Linux installer (`BundleInstaller` of
  `torchsnap-platform` has no Linux implementation). Only AppImages could be
  replaced in place by an updater; the tarball install and other formats
  cannot. `LinuxPackage` of `release_file.rs` already tells the two apart.
- Packages from `.deb`, `.rpm` or Flatpak are updated by their package
  manager, so an in-app install would be wrong there. The update window would
  only notify for those formats. No release ships one today, and
  `release_file.rs` would count such an install as the tarball.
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
