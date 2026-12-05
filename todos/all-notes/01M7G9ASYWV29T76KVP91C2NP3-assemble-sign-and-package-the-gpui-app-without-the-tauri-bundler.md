---
title: "Assemble, sign and package the GPUI app without the Tauri bundler"
kind: feature
component: project
origin: discussion
tags: [gpui-rewrite, macos, ci]
---
# Assemble, sign and package the GPUI app without the Tauri bundler

`tauri build` assembled, signed, notarized and packaged the app. Without Tauri the repository needs its own bundle assembly, signing, notarization, DMG, update-archive signing and release recipes, plus a raised macOS minimum with protection for old Macs. REL has the full specification (sections 4 to 8 and 10 to 12). LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH, REL, DOCS are the plan files named in the plan todo. Jakob's confirmed answers: first release through the existing feed at parity, macOS minimum raised with feed-side protection, styled DMG via dmgbuild, one arm64 DMG, identifier `app.torchsnap`, Accessory app (no Dock icon), restart after install kept.

## State (2026-11-16)

Merged: R1 bundle assembly and the macOS floor (3e49a76f, 5d3a8ca5, c2044f5c, 8347a8ec, 72a7ac32; ADR 0080 and 0088, floor measured as macOS 11.0), R2 signing and notarization (2a6ec0b4), R3 DMG with dmgbuild (783f126d, 176bb912; ADR 0087), R4 archive signing tool and feed (3dd0d4bb, 98f5390c, 30073b80; ADR 0086). The old recipes keep working for Tauri hotfix releases built from `main` until the cutover.

## Scope (what remains)

- R5 release recipes (`just/release.just` rewrite, lands right before the cutover): `release-build` and `release-publish` with the new tools, version only bumped in `torchsnap-app`, release notes and `release.json` feed content, polling `latest.json` with cache busting for up to 20 minutes after the web deploy and printing a manual check on timeout. The Homebrew cask bump of README step 9 stays; the cask changes are the todo "Update the Homebrew cask for the GPUI app".
- R12 ADRs and release docs: collect the texts the packages wrote and finish them (0086 sign-update, 0087 dmgbuild, 0088 macOS minimum file, 0089 updater engine, 0090 bridge; the ADR registry is the docs plan section 1; 0077, 0079, 0080 and 0086 to 0089 are still "Proposed").
- Doc notes still to deliver: "how update archives are signed", "release procedure", "release.env variables".
- Run `release-build` with the sandbox disabled (project rule).

## Done when

Tool tests for bundle, verify-bundle, notarize (stub), dmg, sign-update (feed, bad signature) and the release recipe text pass; `just fullcycle` stays green. The hop rehearsal is part of the verification todo.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
