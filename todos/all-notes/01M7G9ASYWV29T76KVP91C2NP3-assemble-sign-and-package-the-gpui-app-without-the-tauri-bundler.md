---
title: "Assemble, sign and package the GPUI app without the Tauri bundler"
kind: feature
component: project
origin: discussion
tags: [gpui-rewrite, macos, ci]
---
# Assemble, sign and package the GPUI app without the Tauri bundler

`tauri build` assembled, signed, notarized and packaged the app. The GPUI app does this with its own recipes. Bundle assembly, the raised macOS minimum, signing, notarization, the dmgbuild DMG, the archive signing tool and feed, and the `just/release.just` recipes are merged (ADRs 0080, 0086, 0087, 0088). What remains is below.

Jakob's decisions: first release through the existing feed at parity, macOS minimum raised with feed-side protection, styled DMG via dmgbuild, one arm64 DMG, identifier `app.torchsnap`, Accessory app (no Dock icon), restart after install kept.

## Remaining

- Cutover: `just/release.just` no longer mentions Tauri, but whether the old Tauri recipes are gone and releases now run from the new recipes is unconfirmed. Check that state before treating the cutover as done.
- Doc notes "how update archives are signed", "release procedure" and "release.env variables": a phrase search of `torchsnap-docs-gpui-rewrite/src` found none of them. They are not yet found and need checking, then writing where missing.
- The Homebrew cask bump stays in its own todo "Update the Homebrew cask for the GPUI app".
- Run `release-build` with the sandbox disabled (project rule).

## Done when

Tool tests for bundle, verify-bundle, notarize (stub), dmg, sign-update (feed, bad signature) and the release recipe text pass; `just fullcycle` stays green. The hop rehearsal is part of the verification todo.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
