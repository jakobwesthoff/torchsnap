---
title: "A slow action's dismiss hides a launcher the user opened again"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, concurrency, ux]
---
# A slow action's dismiss hides a launcher the user opened again

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O2-2, at `542da996`). An action's `PostAction::Dismiss` is applied without checking that the launcher which started it is still the one on screen. A slow action that finishes after the user hid and reopened the launcher dismisses the new one and clears its query.

## Problem

`crates/torchsnap-app/src/windows/launcher/mod.rs`, `run_entry` (around lines 458-466): after `background_spawn(… backend.execute(..))`, `Ok(PostAction::Dismiss) => return cx.update(session::dismiss)`. The `WeakEntity` of the starting view is used only for the error footer (around 472). `session::dismiss` (`session.rs`, around 163) acts on whatever window `launcher_window(cx)` returns and clears the kept query. Read in the code (2026-11-17).

## Impact

Gadget actions run WASM and may do network or file work for seconds. Enter on a slow entry, Escape, hotkey again, type a new query: the old action completes and the new launcher fades out under the user's hands, the typed query lost.

## Suggested fix

A show generation in the launcher, bumped in `prepare_show`, captured when the action starts; Dismiss applies only when it still matches, otherwise a debug log. A Quit result stays unconditional, since quitting is the action's whole effect.

## Test

Launcher test with a backend whose `execute` blocks on a channel: run the entry, dismiss, show again, release the channel, `run_until_parked`; the launcher is still visible with its query.
