# 88. Take the macOS minimum from one file and carry it into the feed

Date: 2026-11-15

## Status

Accepted

## Context

An installed Torchsnap 0.16 cannot decline an update by the Mac's macOS
version: the check request carries no OS version and the updater never
inspects the archive for one (ADR 53). Torchsnap ships for arm64 only (ADR 48),
and no Apple silicon Mac runs a macOS older than 11.0.

The floor of the GPUI release was measured on the experiment's release binary:
`vtool -show-build` reports `minos 11.0` and the binary links only system
frameworks, with no dylib of its own. The Metal shaders embedded in it target
`macosx10.15.7`. The Tauri build declared 10.13.

## Decision

`packaging/macos/min-macos` holds the minimum, one line (`11.0`). It feeds:

- `MACOSX_DEPLOYMENT_TARGET` of the build: `.cargo/config.toml` carries the
  same value, and a test fails when the two differ,
- `LSMinimumSystemVersion` in the Info.plist, rendered by `tools/bundle-app`,
- `min_macos` in `release.json`,
- `tools/verify-bundle`, which fails when the binary's minos, the plist and the
  file disagree.

The asset catalog stays compiled for 10.13 (ADR 60).

## Consequences

- Raising the minimum is one edit of the file plus the same value in
  `.cargo/config.toml`. The checks name whichever of the three numbers lags.
- Cargo's environment value rises from 10.13 to 11.0, so crates with a `cc`
  build script recompile once. A `tauri build` still passes its own value.
- The Metal shader target (10.15.7) is below the floor and does not raise it.
- Symbol-level availability of the system frameworks is not measured. Only the
  binary's declared minimum is.
- Layers that keep an update away from a Mac below the minimum belong to the
  updater and are not decided here.
