---
title: "Run the opener calls of windows on core's blocking pool"
kind: improvement
component: ui
horizon: next
origin: implementation
tags: [gpui-rewrite, concurrency, error-handling]
---
# Run the opener calls of windows on core's blocking pool

Found on 2026-11-17 by the agent that moved gadget code and untrusted decoding off GPUI's background threads (gpui-rewrite b30cf823, ADR 0102). Three window actions still hand a path or a link to the platform's opener on GPUI's background executor, where a panic aborts the whole app instead of becoming a reported failure. Jakob (asqr 01M7NGH6ZN9GQNNAGYB1W7YHZY, 2026-11-17): "anlegen und als nächstes erledigen".

## Problem

`crates/torchsnap-app/tests/architecture.rs`, `BACKGROUND_ALLOWLIST` (around line 839), allows exactly these GPUI background tasks in windows, each with its reason:

- `windows/launcher/mod.rs`, `reveal_in_finder` (around line 979): "Reveal in Finder" for a launcher result; the opener waits for Launch Services.
- `windows/update/mod.rs`, `open_url`: links in the update window; the opener waits for the system to start the handler.
- `windows/settings/page_view.rs`, `open_in_system`: links on settings pages.

They are platform calls, not gadget code, so they were left out of ADR 0102's scope. GPUI's macOS dispatcher runs background runnables without catching a panic (Zed `faf8f0b6`, `crates/gpui_apple/src/dispatcher.rs`, around 192-200), so a panic in the opener or its argument handling ends Torchsnap. The other allowlist entries (two awaits of model futures in `settings/pages/host_pages.rs`, the emblem rasteriser in `settings/pages/emblem.rs`) are not this todo's subject.

## Suggested fix

Route the three calls through a model that holds a `BlockingPool`, as `LauncherJobs` (`models/launcher_jobs.rs`) and `LoginItemModel` do, so a failure or panic becomes a reported error (the launcher footer, an update-window or settings notice) and the work runs on the same pool as other blocking port calls. Remove the three entries from `BACKGROUND_ALLOWLIST`; the architecture test then guards it. Keep the window-side owners of the tasks as ADR 0090 and 0102 require.

## Tests

- Per window, an opener fake that panics: the window shows the failure and the test does not panic (red today: the panic reaches the test thread).
- The opener call runs on a pool thread, not the test thread (thread ids differ), as in `windows/launcher/jobs_tests.rs`.
- `windows_start_no_background_task_outside_the_allowlist` with the three entries removed.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
