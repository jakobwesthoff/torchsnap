---
title: "Assemble, sign and package the GPUI app without the Tauri bundler"
kind: feature
component: project
status: blocked
origin: discussion
tags: [gpui-rewrite, macos, ci]
---
# Assemble, sign and package the GPUI app without the Tauri bundler

`tauri build` assembled, signed, notarized and packaged the app. Without Tauri the repository needs its own bundle assembly, signing, notarization, DMG, update-archive signing and release recipes, plus a raised macOS minimum with protection for old Macs. REL has the full specification (sections 4 to 8 and 10 to 12). LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH, REL, DOCS are the plan files named in the plan todo. Jakob's confirmed answers: first release through the existing feed at parity, macOS minimum raised with feed-side protection, styled DMG via dmgbuild, one arm64 DMG, identifier `app.torchsnap`, Accessory app (no Dock icon), restart after install kept.

## Scope

Packages of REL section 3 (ids as there), old recipes keep working for Tauri hotfix releases built from `main` until the cutover, new recipes go into new files:

- R1 bundle assembly and the macOS floor: `packaging/macos/Info.plist.in` (from `src-tauri/Info.plist`), `packaging/macos/min-macos` (one line, the single source of truth; `.cargo/config.toml` `MACOSX_DEPLOYMENT_TARGET` equals it, with a tool test), `packaging/macos/resources.manifest`, `tools/bundle-app`, `tools/verify-bundle`, `just/bundle.just`, Python tests building a bundle from a stub binary. Measure the real floor (probably macOS 11.0 on arm64) and report it. Works on the experiment binary from day one; `src-tauri` plist and entitlements are copied with equality tests until the cutover. Release builds use a target directory in `/private/tmp` with path remap; the bundle gate runs on `$HOME` and checkout paths and allowlists known `/Users/` strings (metallib paths).
- R2 signing and notarization (`tools/notarize`, `just/sign.just`): the first task is a hardened-runtime trial with the real GPUI binary loading gadgets from the compile cache (the spike bundle was never launched, `LOG/plans/spike-bundle.md`). Notarization logic is tested against a stub `xcrun`; one real notarization by the lead. ADR 0080 (assemble, sign, notarize and package without the Tauri bundler; amends 0035, 0046 to 0050, 0052, 0060, 0061, 0068).
- R3 DMG with dmgbuild (`packaging/macos/dmg-settings.py`, `tools/build-dmg`, `just/dmg.just`): check that dmgbuild takes `assets/dmg-background/dmg-background.tiff` unchanged, fall back as REL R3 lists; tests read the written `.DS_Store` (window 640x500, icon positions, Applications symlink, background alias).
- R4 archive signing tool and feed (`tools/sign-update/`, Rust crate `torchsnap-sign-update`, `tools/release-feed` changes, `packaging/updater/pubkey.txt` byte-identical to the Tauri updater pubkey). The release key stays out of every log (project rule).
- R5 release recipes (`just/release.just` rewrite, owned by R5, lands right before the cutover): `release-build` and `release-publish` with the new tools, version only bumped in `torchsnap-app`, release notes and `release.json` feed content, polling `latest.json` with cache busting for up to 20 minutes after the web deploy and printing a manual check on timeout, the Homebrew cask bump at the end.
- R12 ADRs and release docs: collect the texts the packages wrote and finish them (ledger numbers: 0086 sign-update, 0087 dmgbuild, 0088 macOS minimum file, 0089 updater engine, 0090 bridge; the ADR registry is DOCS section 1).
- Doc notes: `bundle-and-dmg`, `minimum-macos`, "how update archives are signed", "release procedure", "release.env variables".

The cutover edit of `Justfile`, `just/quality.just` and the rest of REL R9 belongs to the removal step.

## Done when

Automated: tool tests for bundle, verify-bundle, notarize (stub), dmg, sign-update (feed, bad signature) and the release recipe text pass; `just fullcycle` stays green. Person-deferred (`LOG/for-jakob.md`): the Homebrew tap cask bump as in README step 9, with the cask's `depends_on macos` and `zap` paths for the GPUI app; the hop rehearsal is part of the verification step. Run `release-build` with the sandbox disabled (project rule).

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Build the four-crate skeleton and test gates for the GPUI app](01M7G96Y6PP01KB41FF0W9BCY2-build-the-four-crate-skeleton-and-test-gates-for-the-gpui-app.md)
