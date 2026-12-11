---
title: "Build, bundle and verify a Linux release"
kind: feature
component: project
status: needs-discussion
origin: discussion
tags: [linux]
---
# Build, bundle and verify a Linux release

macOS has a release path: `just bundle`, signing, notarization, the DMG, `release-build` and `release-publish`, all `[macos]` recipes (`just/bundle.just`, `just/release.just`), and a feed `release.json` with one platform, `darwin-aarch64` (`tools/release-feed`). Linux has none of it. This todo is the packaging of the first Linux release and the last piece of work of the plan. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`, section 3).

## Decisions

- 2026-12-10, Jakob: the formats are an AppImage plus a tarball of the same layout. The first beta tester may get a hand-assembled tarball before this todo is done.
- 2026-12-10, Jakob: x86_64 first.
- 2026-12-10, Jakob: no promise for any distribution.

## Goal

A recipe that builds the release binary and assembles the Linux layout, from it the AppImage and the tarball, a `verify-bundle` variant, and the feed entry for Linux.

## Scope

- The layout of ADR 78: the executable and the `torchsnap-helper-compile` helper in `bin/`, the resource directory `share/torchsnap/` with the names the files have in `Contents/Resources`. In it the same resource list as the macOS manifest without `.icns` and `Assets.car`; next to it a `.desktop` file, the icon from the icon todo, a MIME XML for the `.torchsnap` file type.
- A Linux list of the required files, the counterpart of `packaging/macos/required-resources.txt`, for the Linux `verify-bundle`. `REQUIRED_RESOURCES` in `crates/torchsnap-platform/src/resource_name.rs` stays the list of the macOS bundle (decided 2026-12-10).
- `tools/verify-bundle` and `tools/bundle-app` build Mach-O stubs in their tests, and `just fullcycle` ends in `just bundle-smoke`, which fails on Linux. They need Linux variants. The todo that reworks the just recipes touches the same files (linked below).
- A signed `linux-x86_64` entry in the feed written by `tools/release-feed`: the AppImage of the version and its minisign signature with the update key. macOS and Linux release in lockstep, every version for both. The client reads the entry and links to the version's release page (ADR 86); a feed without the entry is no update on Linux.
- The licences: `THIRD-PARTY-NOTICES` and the Noto Color Emoji notice (OFL-1.1) travel with the package, and the Linux target must add no crate outside the accepted licences.
- The glibc a release links against is set by the build machine.

## Open questions

- Where the Linux release is built. ADR 0024 keeps every signing key and token off GitHub, and the update feed is signed with the updater key (ADR 0025). Jakob would build Linux releases in CI, since no notarization is needed. Either CI holds the updater key as a secret, which ADR 0024 forbids today, or CI builds the artifact only and the local release step verifies it and signs the feed. Not decided.
- Which container or distribution the build uses for the glibc floor.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Rebuild the just recipes as a few generic recipes that compose by dependencies](01M9076G6Z74M9XNGHZAR0T2T7-rebuild-the-just-recipes-as-a-few-generic-recipes-that-compose-by.md), both rework the recipes
