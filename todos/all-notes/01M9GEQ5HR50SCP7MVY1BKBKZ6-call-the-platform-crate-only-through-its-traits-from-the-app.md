---
title: "Call the platform crate only through its traits from the app"
kind: refactor
component: platform
origin: discussion
tags: [linux]
---
# Call the platform crate only through its traits from the app

A few places in `crates/torchsnap-app` name `torchsnap_platform::macos::*` or GPUI's macOS-only meaning of a call behind their own `cfg`, so each needs a second branch for Linux. The platform-separation round of 2026-12-10 decided to move them behind the platform crate before Linux code lands, so that the app keeps only the one composition `cfg` in `crates/torchsnap-app/src/platform.rs`.

## Proposal

- `main.rs` starts the app with `WindowingRequest::Headless` under `cfg(target_os = "macos")`. On macOS that means Accessory (no Dock icon); on Linux it would mean no display server at all. Move it into `platform::start_accessory(app)` in `crates/torchsnap-app/src/platform.rs`, next to `build`, with the macOS body and a pass-through elsewhere.
- `read_system_reduce_motion` in the same file names `MacAppearance` directly; take the appearance service from the one factory instead.
- `accelerator_name` in `crates/torchsnap-app/src/shell/key_source.rs` is a `cfg` pair; the name of a physical key belongs to the platform's key capture service.
- The single-instance guard and the control socket directory are the other two; the single-instance work removes their `cfg` (todo "Guard the single instance on Linux and forward the launch").

## Decisions

- 2026-12-10, Jakob: `start_accessory` in `platform.rs` (not `set_activation_policy` inside the run closure, not the `cfg` in `main.rs`).
- 2026-12-10, Jakob: the direct macOS calls move behind the platform traits before any Linux code.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
