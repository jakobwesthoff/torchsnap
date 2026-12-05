---
title: "Show a running retry of a failed settings save and announce a retry that fails again"
kind: improvement
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, ux, accessibility]
---
# Show a running retry of a failed settings save and announce a retry that fails again

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding S5, range `542da996..93d8336a`). Pressing Retry on the failed-save banner in Settings or on the launcher notice shows nothing while the retry runs, and a retry that fails with the same error leaves the banner and its accessibility node unchanged.

## Problem

`crates/torchsnap-app/src/windows/settings/mod.rs`: the save-failure observer (around lines 107-113) re-renders only when `save_failure` differs. `crates/torchsnap-app/src/models/settings.rs` sets and notifies only when the error differs (around 618-624), and `retry_save` (around 443-452) has no visible running state, although `is_writing()` exists. The gadget start card shows "Retrying {name}..." (`settings/mod.rs` around 174-179); the save banner and the launcher notice (`windows/launcher/mod.rs` around 976-1003) have nothing like it. Read in the code, not run, 2026-11-20. The settings tests (around `tests.rs` 656-700) cover only a retry after the disk healed.

## Impact

With the disk still full or the file read-only, the user presses Retry and sees no sign that anything happened; VoiceOver announces nothing.

## Suggested fix

While a retry's drain runs, the banner and the launcher notice show "Retrying..." with the action disabled, following the gadget start card. A retry that fails again re-announces the alert (a fresh node id or a counter), so VoiceOver speaks it.

## Test

With failing saves kept on, press `save-failure-action`: the retrying text shows; after parking, the error banner is back with a changed announcement (red today). The same for the launcher notice.
