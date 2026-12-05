---
title: "just install rewrites the tracked tray icon in a fresh checkout"
kind: bug
component: project
origin: implementation
tags: [tooling]
---
# just install rewrites the tracked tray icon in a fresh checkout

In a fresh checkout or worktree, `just install` regenerates the tracked `assets/tray-icon/tray-icon-template.png`, and the local ImageMagick writes different bytes of the same size (2001 B), so `git status` shows the file modified. Found on 2026-10-23 by several agents working in new worktrees, when the file was still `src-tauri/icons/tray-icon-template.png`; each restored it with `git checkout --`. The recipe is unchanged by the move to `assets/tray-icon/`, and the problem was not reproduced there.

## Problem

`asset-tray-icon` in `just/assets.just` skips the work only when the output is newer than its source:

```bash
if [ -f "$tray" ] && [ "$tray" -nt "$src" ]; then
```

`just install` runs `assets`, which includes `asset-tray-icon` (`just/install.just`, README "Setting up a fresh checkout"). A fresh checkout writes both `assets/tray-icon/tray-icon-template.png` and `assets/snappy-tray-template-3-44px.png` with about the same mtime, so `-nt` is false and the recipe regenerates the tracked file with `magick` and `tools/png-to-alpha-mask`. That the byte difference comes from the ImageMagick version is not verified.

The same `-nt` pattern appears in the other recipes of `just/assets.just`, for the document icon (line 32) and the time-zone table (line 150).

## Impact

Every new worktree starts dirty, which trips agents' "status must be clean" checks and invites committing a regenerated icon by accident.

## Suggested fix

Decide by content, not by timestamps, for tracked outputs: skip when the tracked file exists and is committed unchanged, or compare a hash of the source recorded next to the output. ADR 30 says outputs of unpinned tools (ImageMagick) are tracked with their sources; regenerating them belongs to an explicit recipe, not to `just install`.
