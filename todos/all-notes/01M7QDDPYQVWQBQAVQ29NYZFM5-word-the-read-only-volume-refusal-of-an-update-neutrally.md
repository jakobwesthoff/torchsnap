---
title: "Word the read-only volume refusal of an update neutrally"
kind: improvement
component: backend
origin: request
tags: [gpui-rewrite, ux]
---
# Word the read-only volume refusal of an update neutrally

Jakob's decision (asqr 2026-11-18): an update refused because Torchsnap runs from a read-only volume that is not a disk image (NTFS, SMB) must not talk about a disk image. Text: "Torchsnap runs from a read-only volume. Move it to Applications to update."

## Current state

`crates/torchsnap-core/src/updates/location.rs` (around line 47) gives "Torchsnap is running straight from the disk image and cannot update itself ..." for every read-only location, including volumes that are no disk image.

## Done when

A disk image keeps its own text and any other read-only volume gets the neutral sentence above; tests pin both cases; the update window's references, if one shows the text, are re-recorded; CHANGELOG under Changed or Fixed.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
