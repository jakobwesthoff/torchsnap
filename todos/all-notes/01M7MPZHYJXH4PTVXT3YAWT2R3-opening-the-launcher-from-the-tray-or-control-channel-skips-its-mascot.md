---
title: "Opening the launcher from the tray or control channel skips its mascot"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review]
---
# Opening the launcher from the tray or control channel skips its mascot

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O2-1, at `542da996`). The tray menu's "Open Launcher" and the control channel's `window.open launcher` open the launcher through `registry::open` directly, bypassing `session::show`. The launcher then opens without its mascot and with a possibly stale reduce-motion value.

## Problem

`crates/torchsnap-app/src/tray.rs` (around lines 273-282) maps `TrayAction::OpenLauncher` to `registry::open(OpenRequest::Launcher)`; `adapters/control_host.rs` `window_open` (around 262) does the same. The launcher's opener (`register::<Launcher>`, `windows/launcher/mod.rs` around 914, then `open_spec`, `shell/registry.rs` around 207) never touches the mascot. Only `session::show` (`windows/launcher/session.rs`, around 109-127) runs `sync_reduce_motion` and `mascot_lifecycle::show_mascot`. Render reads `session::prepared_mascot` (`mod.rs`, around 667), which is None after `release_mascot` or at the first show. The tray's left click (`launcher.toggle`, `tray.rs` around 262) and the control `show` go through `session::show`. Read in the code (2026-11-17).

## Impact

A launcher opened from the menu bar menu shows no mascot (ADR 0094), and `MascotLifecycle.shown` stays false, so mascot setting changes while it is open do nothing. A harness using `window.open launcher` tests a different launcher than users see.

## Suggested fix

One entry point: move the pre-open work (sync reduce motion, show the mascot unless the window is closing) to where every open passes, an opener wrapper or a `WindowSpec::before_open` hook the registry calls for new and revived windows. Tray, control, hotkey and second launch then all reach it.

## Test

Tray test with the real launcher registered (`install_with_mascots` as in the session tests): handle menu item `open-launcher`, assert `prepared_mascot(cx).is_some()`. The same for `GpuiControl::window_open("launcher")`.

## Decisions

- 2026-11-17, Jakob (asqr 01M7NKJ0WGGPG12432YHM6CM4G): every open of the launcher goes through one entry that picks the mascot, and the window owns the decoded image (see the matching todo on the release side). Both are done together.
