---
title: "Keep the restart after a gadget install or uninstall deferred and drop the undo with its backups"
kind: improvement
component: gadget-host
origin: review
tags: [gpui-rewrite, review-2026-11-29, simplification, ux]
---
# Keep the restart after a gadget install or uninstall deferred and drop the undo with its backups

A gadget install, replace or uninstall takes effect only after a restart, because the set of loaded gadgets is fixed at start. Until the user restarts, the installer keeps a record of "what happened since startup" (`PendingChange`), an undo for each change, backups of replaced archives and a restart bar that counts the waiting changes. Jakob decided on 2026-11-30 that the restart stays deferred, as today: no unasked restart after a confirmed install, since a running keep-awake session or an open view would be cut. Only the undo goes, with what exists for it alone.

## Finding

Read from `crates/torchsnap-install/src/` and the app on 2026-11-29 and 2026-11-30:

- `lib.rs`: `GadgetInstaller::undo` (line 298), `UndoResult`, the undo arm of the pending handling (around lines 415-490, which also reads the restored archive's manifest only to fill `UndoResult::restored_version`).
- `pending.rs` (185 lines, `pending_tests.rs` 204): `PendingChange` with `Installed`, `Replaced { previous_version }`, `Uninstalled` and `Reinstalled { manifest }`, and a transition table of 12 rows in the module doc, of which "`Reinstalled` + undo = `Uninstalled`" and the undo rows are undo-only. `Reinstalled` is the state of an uninstall followed by a fresh install of the same id. Its only undo-specific row is "`Reinstalled` + undo = `Uninstalled`". Whether it still differs from `Replaced` because of the uninstall marker (the gadget's data deleted at the next start) is for the work to settle with the transition tests; if it does not, it folds into `Replaced`.
- `decision.rs` (239 lines): `decide_install` and `decide_uninstall` read the `Reinstalled` arm at line 234.
- `archive_ops.rs`: `publish_replace` keeps the current archive as `.<id>.torchsnap.prev` "for undo" (`backup`, `has_backup`, `restore_backup`, `remove_stale_backups`), and `remove_user_gadget` keeps the archive that was on disk at startup as the backup for an uninstall. The app side: `InstallPort` and its model carry the undo (`ports/install.rs`, `models/install.rs`, `adapters/install.rs`), the Gadgets page shows an Undo per pending change (`windows/settings/pages/gadgets.rs`), the restart bar counts changes (`windows/settings/install/bars.rs`).

## Do the backups serve anything besides undo?

Checked in `archive_ops.rs` on 2026-11-30. One more reason is written in the code: `publish_replace` renames the current archive instead of copying it "which keeps its inode, so a running gadget holding it open keeps reading the same bytes". A rename of the staged archive over the old one, and `remove_file` for an uninstall, keep the old inode alive for an open handle on macOS and Linux in the same way, so the backup is not needed for that. `ArchiveSource` (`crates/torchsnap-gadget-source/src/source.rs`) opens the file once and keeps the handle; its `archive_path` is only a getter, to be checked for callers that reopen by path. The start-up sweep `remove_stale_backups` and the crash windows around the backup renames exist only because of the backups. On Windows an open file cannot be removed, which that platform's install would handle on its own. So the `.prev` backups, `restore_backup`, `remove_stale_backups` and the backup rename of `remove_user_gadget` go with the undo, unless the check of the callers of `archive_path` finds a reader that reopens the archive by path.

## Proposal

Remove `undo`, `UndoResult`, the undo rows of the pending transitions and, if the check above allows, `Reinstalled`, the `.prev` backups with their start-up sweep, the Undo button and its wording on the Gadgets page, and the undo in the port, model and adapter. Keep the pending record, the deferred restart (`restart_to_apply`, the reopen marker), the uninstall markers and `process_uninstall_markers`, and the restart bar. A user who regrets a replace or an uninstall installs the old archive again.

## Done when

- No undo exists in the install crate, the port, the model or the Gadgets page, and the tests of the transitions and decisions cover each remaining state, including an uninstall followed by an install of the same id.
- No `.prev` file is written or swept; a replace and an uninstall of a gadget that is running leave it running until restart, checked with a test that holds the archive open.
- The Gadgets page screenshots, the user docs in torchsnap-docs (an Undo is described there if it was), the gadget developer docs and the CHANGELOG are updated.

## Decisions

- Jakob, asqr round 95, 2026-11-30: keep the deferred restart; drop only the undo. The `Reinstalled` state and the `.prev` backups go with it if nothing else needs them; the check above finds nothing besides the open-handle point for the backups, and leaves `Reinstalled` to the work.

Found by Fable in the review of 2026-11-29 (simplification).
