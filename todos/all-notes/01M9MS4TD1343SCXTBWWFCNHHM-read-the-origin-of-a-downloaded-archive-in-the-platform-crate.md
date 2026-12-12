---
title: "Read the origin of a downloaded archive in the platform crate"
kind: refactor
component: platform
horizon: next
origin: discussion
tags: [macos, api-design]
---
# Read the origin of a downloaded archive in the platform crate

`crates/torchsnap-install/src/provenance.rs` reads the macOS extended attributes `com.apple.metadata:kMDItemWhereFroms` and `com.apple.quarantine` itself, through `getxattr` behind `#[cfg(target_os = "macos")]`, for the download line of the install review. That is operating system code outside `torchsnap-platform`. Found on 2026-12-12 in the sweep for platform code outside the platform crate.

## Decisions (Jakob, 2026-12-12)

- A platform trait `Downloads` with `origin(file)` answering an optional `DownloadOrigin` (download URL, referring page, the app that downloaded it). The macOS implementation reads both attributes and parses them.
- `torchsnap-install` takes a port `ProvenanceSource` with `provenance(archive)`; the app's adapter maps it onto `Downloads`.
- Linux stays without an origin for now (`Unsupported`, the review shows no download line); the freedesktop attributes `user.xdg.origin.url` and `user.xdg.referrer.url` get a todo of their own.
