---
title: "Return nothing from install, uninstall and undo, since the app discards the IPC-era result structs"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Return nothing from install, uninstall and undo, since the app discards the IPC-era result structs

Found in the simplification review of 2026-11-29. `GadgetInstaller` and `InstallQueue` answer each operation with a result struct that the React Settings page read over the Tauri IPC: `InstalledGadgetInfo`, `UninstallResult`, `UndoResult`. The GPUI app maps every one of them to `()` and reads the pending overview instead. Building them costs a field that is always `true`, a version comparison, and for an undo a second open and parse of the restored archive, whose failure turns an undo that already happened into an error.

## Finding

- `crates/torchsnap-install/src/lib.rs`: `InstalledGadgetInfo` (114-123, with `requires_restart`, `previous_version`, `version_relation`), `UninstallResult` (129-133, "Kept as a struct ... so future fields ... can be added without breaking the IPC contract"), `UndoResult` (140-145). The module doc (lines 11-13) says "All operations return `requires_restart: true` because the set of loaded gadgets is frozen after startup".
- Built at `install_staged` (end, around 403: `requires_restart: true`), `uninstall_with` (around 580: `requires_restart: true`), `undo` (around 484: `requires_restart: pending.get(..).is_some()` and `restored_version`).
- `restored_version` and `manifest_on_disk` (around 488-511) open the restored archive with `ArchiveSource::open` and parse its manifest only to fill `UndoResult::restored_version`. They run after the archive and marker moves, so a failure there returns `Err` for an undo whose files are already back.
- `InstallQueue::confirm` (`queue.rs:333`) returns `InstalledGadgetInfo`.
- The app: `crates/torchsnap-app/src/adapters/install.rs`, `uninstall`, `uninstall_unloaded`, `undo` and `confirm` all end in `.map(|_| ())` (around 126-160). No other reader outside the crate's tests (31 test lines read these fields).

## Why it is worth less than it costs

The case it served, a web page that showed a banner from the operation's answer, is gone. What remains is dead data with a misleading doc ("uses `requires_restart` to decide whether to show the restart prompt"), plus one real hazard: the undo's error path after success. The app's model reports a failed undo as "The change was not undone".

## Proposal

Return `anyhow::Result<()>` from `install_staged`, `uninstall`, `uninstall_unloaded`, `undo` and `InstallQueue::confirm`; delete the three structs, `restored_version` and `manifest_on_disk` (if nothing else uses them) and the stale module doc lines; keep `VersionRelation` only where the review uses it (`decision.rs`). Rewrite the tests that read the fields to check the pending overview, which is what the UI shows.

What is lost: nothing the app uses. A future caller that wants the installed version reads the pending overview.

## Effort and risk

Small. Check `crates/torchsnap-install` tests, the app's install model and port fakes (`crates/torchsnap-app/src/test_support/install.rs`), and that the Serialize removal in the related todo covers the same types.

## To assess

- Is the "undo fails after success" path reachable in practice (an archive that loaded at startup and cannot be opened again a moment later)? If yes, it is a small bug on its own and wants a regression test first.

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds, one correction: `manifest_on_disk` stays, as the `PendingChange::Installed` arm of `undo` uses it for `record_install`; only `restored_version` goes. The error-after-success path is real in the code (`restored_version(...)?` after the files moved); remove it with a regression test first.
- The undo's error after success was fixed in the commit that adds this line (2026-11-29); the rest stays open.
- Before naming step N9b (same types). Moot if 01M8MJXK9T removes undo; do it anyway if that decision waits.

## Relations

- Relates to: [Remove the JSON serialization the host types kept from the Tauri IPC](01M8MJNZD74PVHM161DHRJ0SH1-remove-the-json-serialization-the-host-types-kept-from-the-tauri-ipc.md), same IPC leftovers, these three types are among them
- Relates to: [Keep the restart after a gadget install or uninstall deferred and drop the undo with its backups](01M8MJXK9TK5BEWFMRY1HN2020-keep-the-restart-after-a-gadget-install-or-uninstall-deferred-and-drop.md), which removes `undo` and `UndoResult` outright (decided 2026-11-30); the parts of this todo that concern `InstalledGadgetInfo` and `UninstallResult` remain

Found by Opus in the review of 2026-11-29 (simplification).
