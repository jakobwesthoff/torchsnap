---
title: "Install updates in place on Linux and Windows"
kind: feature
component: platform
horizon: someday
origin: implementation
---
# Install updates in place on Linux and Windows

Torchsnap updates itself on macOS through an own client of the feed at
`https://torchsnap.app/updates/latest.json` (ADR 0025; the feed and its
format are those of ADR 0025). The feed carries one platform entry,
`darwin-aarch64`, and the engine is macOS only: it tries darwin keys in
`crates/torchsnap-updates/src/feed.rs`, and `crates/torchsnap-platform/src/unsupported/bundle.rs`
refuses the install. This todo holds what was found about installing updates
on Linux and Windows while building the macOS updater. The first Linux
release only checks and notifies with a download link (the todo "Check for
updates on Linux and notify with a download link").

## Decisions

- 2026-12-10, Jakob: the first Linux release checks for updates and notifies with a download link, no install.
- 2026-12-10, Jakob: the first Linux release ships an AppImage and a tarball of the same layout.

## Revisit when

The first Linux release is out, or a Windows release is prepared.

## Linux

- The own client has no Linux installer at all (`BundleInstaller` of
  `torchsnap-platform` has no Linux implementation). Only AppImages could be
  replaced in place by an updater; other formats cannot.
- Packages from `.deb`, `.rpm` or Flatpak are updated by their package
  manager, so an in-app install would be wrong there. The update window only
  notifies and links to the download page for those formats.
- The welcome window's update question would then read "tell me about
  new versions" for the package formats.

## Windows

- The own client needs a Windows `BundleInstaller` and a package format
  first. MSI and NSIS installers offer install modes (`passive`, `basicUi`,
  `quiet`) that a Windows installer would have to choose from.

## What the macOS updater already has

- `release.json` (written by `tools/release-feed`) takes more
  `platforms` entries; the lookup keys live in `feed.rs` and need
  extending for other platforms.
- `updates::location` knows only macOS places that cannot be updated
  (a mounted DMG, App Translocation).
- `just release-build` builds and checks the macOS archive only.
