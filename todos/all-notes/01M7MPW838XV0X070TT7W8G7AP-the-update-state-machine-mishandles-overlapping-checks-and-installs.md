---
title: "The update state machine mishandles overlapping checks and installs"
kind: bug
component: backend
origin: review
tags: [gpui-rewrite, rewrite-review, concurrency, ux]
---
# The update state machine mishandles overlapping checks and installs

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings S2-4, S2-5 and O3-3, at `542da996`). `UpdateMachine` in `crates/torchsnap-core/src/updates/state.rs` handles a request that overlaps another one wrongly in three ways: a manual check during a running check shows a dead idle window, a manual check while an offer waits throws the offer away, and two installs (or a check finishing during an install) can run at once. One state-machine change covers all three.

## Problem

Read in the code (2026-11-17), not reproduced.

1. Manual check during a running check (S2-4). `begin_check` (around lines 203-216) returns None while `check_running`; `run_check` (around 485-495) then only emits `ShowWindow` for a manual trigger and leaves the phase Idle. `finish_check` (around 243-270) sets UpToDate, Unsupported or Failed only when the finishing trigger is manual (`manual.then_some(..)`). `window_closed` (around 612-617) settles to Idle while a check runs (`settles_on_close`, around 335-342, excludes only Available, Downloading, Installing). Scenario: offline user clicks "Check for Updates" while the startup automatic check waits for its timeout: an idle window, "Check Now" does nothing, and the failure is never shown.
2. Manual check while an update waits (S2-5, a regression). The tray item "Update to X…" (shown after "Later") calls `update::check_for_updates` unconditionally (`crates/torchsnap-app/src/tray.rs`, around line 276), which runs a new manual check. The Tauri build's `tray_clicked` showed the waiting offer instead (`git show main:src-tauri/src/updates/mod.rs`, around lines 335-343). `UpdateModel::has_postponed_update` exists but has no caller outside tests. `is_busy` (around 310-312) does not cover `Phase::Available`. Scenario: the window shows "Checking…", the phase leaves Available and the tray label reverts; offline, the phase becomes Failed and the offer the user had is gone from the UI.
3. Install not claimed atomically (O3-3). `install` (around 538-548) reads the offer under one lock (`install_target`) and sets Downloading under another. The window's Install and Retry call `model.install(cx)` unconditionally (`crates/torchsnap-app/src/windows/update/mod.rs`, around 185-195), and `UpdateModel::install` spawns a pool job each time with no in-flight flag (`models/update.rs`, around 124-138). A double click or repeated Return before the phase change comes back starts two downloads and two `BundleSwap::install` calls on one bundle path: one may fail after the other moved the bundle, or both succeed and two relaunches are arranged. Separately, `finish_check` ignores the current phase and returns Available with `show_window` for a found update, so a check that started before an install puts the window back to Available with a live Install button in the middle of a download.

## Suggested fix

- A manual request during a running check sets Checking and marks the run manual, so its end is shown; closing the window while a check runs does not settle to Idle.
- A manual check while `Phase::Available` only shows the window. The rule lives in the machine, so tray, the General page button and the control API behave alike.
- `begin_install` sets Downloading and an installing flag under the same guard that returns the offer, and `is_busy` covers the flag. `finish_check` keeps a Downloading or Installing phase and drops every effect except `record_last_check`.

## Test

- `begin_check(Automatic)`, then `run_check(Manual)`: phase Checking; finish the automatic run with NothingNew: phase UpToDate. Closing the window during Checking keeps Checking.
- Tray click on "check-updates" with a fake in Available: no manual check, the update window opens.
- A backend whose install blocks on a barrier: `install()` from two threads runs the backend install once, the second returns NothingToInstall. A check that blocks, then `install()`, then the check releases with Found: the phase stays Downloading or Installing and no ShowWindow is emitted.
