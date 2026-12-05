---
title: "A release can ship the bangs gadget without its bundled bang data"
kind: bug
component: project
origin: review
tags: [gpui-rewrite, rewrite-review, tooling]
---
# A release can ship the bangs gadget without its bundled bang data

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S3-3, at `542da996`). Nothing in the release path ensures that the bangs gadget's gitignored `assets/bang.json` exists. A bundle built without it ships the gadget with no offline fallback, and no check fails.

## Problem

`.gitignore` (around line 53) ignores `gadgets/bangs/assets/bang.json`. `just/bangs.just` downloads it, and only `just install` (assets) calls that. `just bundle` and `release-build` call `stage-bundled-gadgets`, then `build-gadget bangs`, then `package-gadget`, a blacklist zip that packs the file if present and says nothing if not. `bangs` is in `gadgets/bundled.toml`. `gadgets/bangs/src/lib.rs` (around line 40 and 505-512) reads `assets/bang.json` as the fallback when the live fetch fails. `packaging/macos/required-resources.txt` only requires `gadgets/` to hold a file, and `tools/verify-bundle` does not open the archives. `bangs.just` (around line 19) uses `curl -sL` without `-f`, so an HTTP error page lands in `bang.json`. Read in the code (2026-11-17).

## Impact

A maintainer on a fresh clone or a second Mac runs `just release-build` without `just install`. The release passes every check, and users who are offline or whose DuckDuckGo fetch fails get no bangs. The Tauri build had the same gap, but the rewrite added `verify-bundle`, which claims to catch missing resources.

## Suggested fix

`verify-bundle` opens each bundled gadget archive and checks its declared required assets (for bangs, `assets/bang.json` present and parsing); `build-gadget` for bangs depends on the asset recipe; `asset-bang-data` uses `curl -fsSL`.

## Test

A tools/tests case that stages the bangs archive without `bang.json` and expects `verify-bundle` (or the recipe) to fail.

## Relations

- Relates to: [Validate the bang database download before committing it](01KWG3WT32023NB3XKV6EMNKTW-validate-the-bang-database-download-before-committing-it.md), the runtime side of the same data
