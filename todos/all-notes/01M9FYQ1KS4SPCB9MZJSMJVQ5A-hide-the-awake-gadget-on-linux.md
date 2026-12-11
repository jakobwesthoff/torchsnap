---
title: "Hide the Awake gadget on Linux"
kind: improvement
component: gadgets
origin: discussion
tags: [linux]
---
# Hide the Awake gadget on Linux

The Awake gadget has one backend, Amphetamine.app on macOS through AppleScript (`gadgets/awake/src/backend/amphetamine.rs`). On other platforms it stays silent and contributes no launcher entries (module comment of `gadgets/awake/src/lib.rs`), but it ships in the bundle (`gadgets/bundled.toml` lists `awake`). Decided 2026-12-10: the first Linux release hides it. A real backend is its own todo, linked below.

## Goal

The Linux build does not offer the Awake gadget anywhere: not as a launcher entry and not in the gadget list of the settings.

## Open questions

- How a gadget is hidden per platform. Whether the settings list shows it today on Linux was not checked.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
