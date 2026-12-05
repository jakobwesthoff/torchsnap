---
title: "Show images from a gadget's own files once a capability writes them"
kind: feature
component: gadget-host
horizon: someday
origin: discussion
tags: [gpui-rewrite, security]
---
# Show images from a gadget's own files once a capability writes them

Deferred while planning step U5 of the gadget UI plan, large collections, the grid and the detail pane in launcher views (2026-11-20). The gadget UI architecture (section 9.7) lists four image sources for gadget views; the fourth is the gadget's own `files/` root, read by the host after canonicalising and a containment check, never `sql/`, frecency or settings. Step U5 does not build it: no capability lets a WASM gadget write files, and no bundled or third-party gadget can put a picture there, so the source would be unreachable.

## Goal

Build the source together with the first capability that writes gadget files, so a gadget can show a picture it saved.

## Proposal

- Model crate: `ImageRef::file(relative_path)`.
- Vocabulary: `source-kind: file`. Until this lands the validator refuses it as an unknown value.
- Core: a resolver that joins the path under `<gadget-data>/files/` after the asset path rule (no `..` segment, no leading slash, no backslash, no drive letter, no `:` before the first `/`). It opens the file with the hardened open of `crates/torchsnap-base/src/fs_read.rs` (`open_regular_file`: regular file only, no symlink in any component, non-blocking), checks containment against the canonical root and reads at most 8 MiB.
- Session image store: a `StoreKey::File` next to `Bytes` and `Asset`.

## Tests

Refused: a symlink inside `files/`, a path that reaches `sql/storage.sqlite3` through `..`, a FIFO, and a file over 8 MiB. A good file is read and shown.

## Decisions

- 2026-11-20, rewrite lead: `ImageRef::file` and the `files/` root are not built in step U5, since nothing can write files there. U5's ADR (ADR 0048, "Draw large collections, grids, details and images in launcher views", renumbered by the consolidation of 2026-12-05) names the source as deferred until a capability writes gadget files.

## Revisit when

A capability lets a WASM gadget write files into its own data directory.
