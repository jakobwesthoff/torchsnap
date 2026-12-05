---
title: "Return nothing from install and uninstall, since the app discards the IPC-era result structs"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Return nothing from install and uninstall, since the app discards the IPC-era result structs

Found in the simplification review of 2026-11-29. `GadgetInstaller` and `InstallQueue` answer each operation with a result struct that the React Settings page read over the Tauri IPC: `InstalledGadgetInfo` and `UninstallResult`. The GPUI app maps every one of them to `()` and reads the pending overview instead. Building them costs a field that is always `true` and a version comparison.

## Finding

- `crates/torchsnap-install/src/lib.rs`: `InstalledGadgetInfo` (with `requires_restart`, `previous_version`, `version_relation`) and `UninstallResult` ("Kept as a struct ... so future fields ... can be added without breaking the IPC contract"). The module doc says "All operations return `requires_restart: true` because the set of loaded gadgets is frozen after startup".
- Built at the end of `install_staged` (`requires_restart: true`) and in `uninstall_with` (`requires_restart: true`).
- `InstallQueue::confirm` (`queue.rs`) returns `InstalledGadgetInfo`.
- The app: `crates/torchsnap-app/src/adapters/install.rs`, `uninstall`, `uninstall_unloaded` and `confirm` all end in `.map(|_| ())`. No other reader outside the crate's tests (many test lines read these fields).

## Why it is worth less than it costs

The case it served, a web page that showed a banner from the operation's answer, is gone. What remains is dead data with a misleading doc ("uses `requires_restart` to decide whether to show the restart prompt").

## Proposal

Return `anyhow::Result<()>` from `install_staged`, `uninstall`, `uninstall_unloaded` and `InstallQueue::confirm`; delete the two structs and the stale module doc lines; keep `VersionRelation` only where the review uses it (`decision.rs`). Rewrite the tests that read the fields to check the pending overview, which is what the UI shows.

What is lost: nothing the app uses. A future caller that wants the installed version reads the pending overview.

## Effort and risk

Small. Check `crates/torchsnap-install` tests, the app's install model and port fakes (`crates/torchsnap-app/src/test_support/install.rs`), and that the Serialize removal (naming step N9-0, 2026-12-01) covered the same types.

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Before naming step N9b (same types).

Found by Opus in the review of 2026-11-29 (simplification).

## Found in the check of 2026-11-29 (verify batch 02)

`manifest_on_disk` cannot go: the `PendingChange::Installed` arm of `undo` uses it for `pending.record_install`. Only `restored_version` can. The "undo fails after success" hazard is real: `restored_version(..)?` runs after the files have moved.
