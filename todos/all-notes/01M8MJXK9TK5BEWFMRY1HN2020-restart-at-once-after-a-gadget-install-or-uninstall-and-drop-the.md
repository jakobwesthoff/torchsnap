---
title: "Restart at once after a gadget install or uninstall and drop the pending-changes record with its undo"
kind: improvement
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, ux]
---
# Restart at once after a gadget install or uninstall and drop the pending-changes record with its undo

A gadget install, replace or uninstall takes effect only after a restart, because the set of loaded gadgets is fixed at start. Until the user restarts, the installer keeps a record of "what happened since startup" with four states and twelve transitions, an undo for each of them, backups of replaced archives and a restart bar that counts the waiting changes. If the app restarted itself as the last step of a confirmed install or uninstall, none of that state would exist.

## Finding

Read from the module docs and signatures of `crates/torchsnap-install/src/` (2026-11-29):

- `pending.rs` (185 lines, `pending_tests.rs` 204): `PendingChange` with `Installed`, `Replaced { previous_version }`, `Uninstalled`, `Reinstalled`, and the transition table in the module doc (12 rows such as "`Uninstalled` + fresh install = `Reinstalled`", "`Reinstalled` + undo = `Uninstalled`").
- `decision.rs` (239 lines, `decision_tests.rs` 551): `decide_install` and `decide_uninstall` "combine two views of a gadget id: how it was registered at startup (frozen) and what happened to it since".
- `lib.rs`: `GadgetInstaller::undo` (line 298), `UndoResult`, `pending_overview`, `subscribe_pending`, `PendingGadget`, `restart_to_apply` (line 321).
- `archive_ops.rs`: `publish_replace` keeps the current archive as `.<id>.torchsnap.prev` "for undo", `restore_backup`, `remove_stale_backups`, and the uninstall keeps "the archive that was on disk at startup ... as the backup for undo".
- The app: `InstallPort` and its model carry the pending overview and the undo (`ports/install.rs`, `models/install.rs`, `adapters/install.rs`), the Gadgets page shows per-gadget pending states with undo (`windows/settings/pages/gadgets.rs`, 10 mentions of undo), the restart bar counts changes (`windows/settings/install/bars.rs:26-48`).
- Two open todos exist only because of this state: `01KPDZ9QVQAWTYCX1748YV9RB7-mark-gadgets-with-pending-changes-in-the-settings-sidebar.md` and `01M806152289W66FFNATG3KSHH-keep-a-gadget-archive-when-the-app-stops-between-its-backup-rename-and.md` (a crash window in the backup step).

The relaunch itself already exists: `restart_to_apply` writes a reopen marker and relaunches, and the next start opens Settings on the Gadgets section.

## Why it is worth less than it costs

The record serves a user who installs or removes a gadget, does not restart, and then installs, replaces, removes or undoes again in the same session. Each of those sequences is handled and tested. The likely sequence is one install followed by the restart the bar asks for anyway, since the new gadget does nothing until then.

The undo serves a user who regrets a replace or an uninstall before restarting. After the restart there is no undo either, so the feature covers only the minutes in between.

Cost: the four-state record, the two-view decisions, the backup files and their cleanup at start, the port, model and page code for pending states, and roughly 750 lines of tests for transitions and decisions alone.

## Proposal

Make the restart part of the operation: the review's confirm button says "Install and Restart" (and "Uninstall and Restart"), the installer publishes the archive or writes the uninstall marker and then relaunches through the existing `restart_to_apply`. Several queued requests are confirmed one after another, or the queue installs all confirmed ones before the one restart; that is the one piece of "since startup" knowledge left, and it lives in the queue.

Then delete `PendingChanges` and `PendingKind`, the pending half of the decisions (they read the registry and the disk only), `undo`, the `.prev` backups with `restore_backup` and `remove_stale_backups`, the pending overview in port, model and page, and the restart bar. The two todos named above close.

Smaller alternative: keep the deferred restart, drop only the undo and the `Reinstalled` state. A user who regrets installs the old archive again.

The larger alternative is the open todo `01KPDSVJ5AT6AGXST1JVA5EEVA-install-uninstall-and-reload-gadgets-without-an-app-restart.md`: with hot loading the record goes as well, at a far higher price.

What would be lost: the choice to keep working and restart later, and the undo. A restart loses no user data, since the launcher holds no documents; how long it takes with all gadgets is to be measured.

## Effort and risk

Medium to large: `torchsnap-install` (pending, decision, lib, archive_ops), the install port, model and adapter, the Gadgets page and its screenshots, the install review buttons, user docs in torchsnap-docs. Uninstall markers and `process_uninstall_markers` stay as they are. Check: an update of a bundled gadget, an install from Finder while Settings are closed, and what happens when the relaunch fails (the archive is published, the next manual start applies it).

## To assess

- Is an immediate restart acceptable to Jakob as a product behaviour, or does a running timer, a keep-awake session or an open clipboard view make an unasked restart too costly? (Awake sessions are the case to look at.)
- If hot loading is planned soon, is it better to leave this alone until then?
- Does any other flow depend on `.prev` backups (the update of bundled gadgets, a failed load)?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: decide. Holds (counts in the working-tree-modified install files drifted).
- Question for Jakob: restart at once after a confirmed install or uninstall (drop the pending record, undo and `.prev` backups), or keep the deferred restart and drop only the undo? A running keep-awake session would end with an unasked restart, which is the case to weigh.
- If not taken, do 01M8MK6F1Q as the smaller step. The install crate has uncommitted edits now (the running loader fix); wait for them.
