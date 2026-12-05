---
title: "Move the macOS code of core::platform into torchsnap-platform behind traits the app hands in"
kind: refactor
component: platform
origin: review
tags: [gpui-rewrite, macos]
---
# Move the macOS code of core::platform into torchsnap-platform behind traits the app hands in

`crates/torchsnap-core/src/platform/` (255 production lines, 2026-11-24)
calls macOS through `objc2` itself: the clipboard
(`platform/macos/clipboard.rs`), the app lookup by bundle identifier and
the app icon (`app_resolver.rs`, `cgimage_conversion.rs`, used by
`icons/app_icon.rs`) and `osascript.rs`, with a `fallback/` twin for other
targets. `torchsnap-platform` already has its own macOS clipboard
(`crates/torchsnap-platform/src/macos/clipboard.rs`). ADR 0073 forbids
core to depend on `torchsnap-platform`, so the code exists twice. Found
by the core crates review of 2026-11-24; Jakob decided the same day to do
it as part of the core crate split.

## Goal

- core keeps only traits for what it needs from the system (clipboard,
  app path and icon for a bundle identifier, running a script), the way
  `platform/app_discovery.rs` and `platform/settings_discovery.rs`
  already work: the embedding app implements them and hands them in.
- The macOS implementations live in `torchsnap-platform`, next to its
  recording fake and the implementation that refuses every call; one
  clipboard implementation, not two.
- `torchsnap-app` wires the platform implementations into core at start.
- core and the builtin gadgets then have no `objc2` dependency, and the
  dependency rule of ADR 0073 stays as it is (core still does not depend
  on `torchsnap-platform`).

## Open questions

- Whether `icons/app_icon.rs` takes the trait at construction (the core
  review proposed passing `app_path_for_identifier` and
  `icon_image_for_path` in) or through `HostServices`.

## Decisions

- 2026-11-24, Jakob: part of the core crate split, not a later step.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
- Relates to: [Split torchsnap-core and the plugin platform into crates](01M8755W6RYH69YSSB82Z0Q2AR-split-torchsnap-core-and-the-plugin-platform-into-crates.md), done together with it
