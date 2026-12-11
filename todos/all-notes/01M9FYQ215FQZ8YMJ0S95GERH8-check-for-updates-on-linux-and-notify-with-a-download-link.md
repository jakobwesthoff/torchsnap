---
title: "Check for updates on Linux and notify with a download link"
kind: feature
component: backend
origin: discussion
tags: [linux]
---
# Check for updates on Linux and notify with a download link

The update client looks for the keys `darwin-<arch>-app` and `darwin-<arch>` in the feed (`crates/torchsnap-updates/src/feed.rs`), and `updates::location` knows only macOS places that cannot be updated. A Linux build outside an app bundle gets the `NotInBundle` message "not running from an app bundle and cannot update itself. Download the new version instead." (`crates/torchsnap-updates/src/location.rs`). Decided 2026-12-10, Jakob: the first Linux release checks for a new version and notifies with a download link. It installs nothing. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`).

## Goal

On Linux x86_64 the app reads the feed entry for Linux, tells the user that a newer version exists, and links to the download page. The update window shows no install button there.

## Proposal

- Feed keys for Linux in `feed.rs`, and the Linux entry of the feed written by `tools/release-feed` (the release todo linked below).
- The update window's wording for a notify-only platform. The window's macOS-only texts ("needs macOS", "This Mac cannot take the update") belong to the wording todo.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Build, bundle and verify a Linux release](01M9FYQ1AQRSPYT5TRHR0ADQ75-build-bundle-and-verify-a-linux-release.md), the feed entry
- Relates to: [Install updates in place on Linux and Windows](01KMH1AH0J1C2CX7PA39RMP7K0-install-updates-in-place-on-linux-and-windows.md), the install half, which stays open
