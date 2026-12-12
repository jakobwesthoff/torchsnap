---
title: "Read where a downloaded archive came from on Linux"
kind: feature
component: platform
origin: discussion
tags: [linux]
---
# Read where a downloaded archive came from on Linux

The install review shows where a picked archive was downloaded from, through the platform service `Downloads` of `torchsnap-platform`. Only macOS implements it (`crates/torchsnap-platform/src/macos/downloads.rs`); on Linux it answers `PlatformError::Unsupported` and the review shows no download line. Decided by Jakob on 2026-12-12 as a later step.

## Goal

A Linux `Downloads` that reads the freedesktop.org extended attributes `user.xdg.origin.url` and `user.xdg.referrer.url`, which Chromium-based browsers set on downloads. The downloading app has no such attribute, so `DownloadOrigin::downloaded_by` stays `None`.

## Open questions

- Which browsers set the attributes. Whether Firefox does is unverified.
- Whether the file systems Linux users keep downloads on carry `user.*` attributes; tmpfs does only in recent kernels.
