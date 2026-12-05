# 65. Require macOS 12 for GPUI

Date: 2026-12-04

## Status

Accepted

Amends [24. Assemble, sign, notarize, package and publish releases locally as one Apple silicon DMG](0024-assemble-sign-notarize-package-and-publish-releases-locally-as-one-apple-silicon-dmg.md)

## Context

ADR 24 sets the macOS minimum at 11.0 in `packaging/macos/min-macos`. Zed's
GPUI builds its Apple platform code for macOS 12:
`crates/gpui_apple/build.rs` passes `-mmacosx-version-min=12.0`, and Zed's
`.cargo/config.toml` sets `MACOSX_DEPLOYMENT_TARGET` to `12.0`. The GPUI
revision Torchsnap now pins needs that minimum.

## Decision

The macOS minimum is 12.0. `packaging/macos/min-macos` holds `12.0`, and
everything ADR 24 derives from that file follows: `MACOSX_DEPLOYMENT_TARGET`
in `.cargo/config.toml`, `LSMinimumSystemVersion` of the bundle and the
feed's `min_macos`.

## Consequences

- A Mac on macOS 11 gets no update to a release built with this minimum: the
  feed check reports the release as `Unsupported` (ADR 25).
- The passages of ADR 24 and ADR 25 that name 11.0 describe the minimum
  before this decision.
