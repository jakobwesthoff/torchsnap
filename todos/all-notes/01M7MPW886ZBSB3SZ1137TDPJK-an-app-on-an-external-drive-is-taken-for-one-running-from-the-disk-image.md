---
title: "An app on an external drive is taken for one running from the disk image"
kind: bug
component: backend
origin: review
tags: [gpui-rewrite, rewrite-review, macos]
---
# An app on an external drive is taken for one running from the disk image

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O3-8, at `542da996`). The updater treats any bundle under `/Volumes` as running straight from the disk image. A Torchsnap installed on an external or second internal drive (`/Volumes/SSD/Applications/Torchsnap.app`) can never update itself and is told something false.

## Problem

`crates/torchsnap-core/src/updates/location.rs`, `install_location_problem`: `if bundle.starts_with("/Volumes") { return Some(LocationProblem::DiskImage) }`. `FeedBackend::check` sets `offer.location_problem` from it (`engine.rs` `location_problem()`), `installable()` refuses the install (`state.rs`, `available.location_problem.is_none()`), and the window shows "Torchsnap is running straight from the disk image … Move it to the Applications folder". The rewrite rewrote this check (bundle-based now; main's `src-tauri/src/updates/location.rs` around line 33 tested the executable path with the same prefix rule) and carried the rule over. Read in the code (2026-11-17).

## Impact

Users who keep apps on an external SSD (common on small-SSD Macs) get a permanent "download instead" path and a wrong explanation. The swap itself would work there, because the staging root stays on the bundle's volume.

## Suggested fix

Detect a disk image by the volume: DiskImage only when the volume is read-only (`statfs` `f_flags & MNT_RDONLY`) or is a disk image (DiskArbitration `kDADiskDescriptionDeviceModelKey` "Disk Image", or `hdiutil info` listing the mount point). Keep the prefix as a cheap first filter. This needs a platform port method, since core cannot call these portably.

## Test

Core test with a fake volume probe: `/Volumes/SSD/Applications/Torchsnap.app` on a writable volume that is not an image gives None; `/Volumes/Torchsnap/Torchsnap.app` on a read-only image gives DiskImage.
