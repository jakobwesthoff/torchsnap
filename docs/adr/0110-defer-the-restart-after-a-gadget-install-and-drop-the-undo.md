# 110. Defer the restart after a gadget install and drop the undo

Date: 2026-11-30

## Status

Accepted

Amends [51. Install gadgets through a review queue with staged copies](0051-install-gadgets-through-a-review-queue-with-staged-copies.md) (no undo, no `.prev` backups)

## Context

An install, replace or uninstall of a gadget takes effect after a restart,
because the set of loaded gadgets is fixed at start. ADR 51 let the user
undo each change until then. For that it kept the replaced or uninstalled
archive as `gadgets/.<id>.torchsnap.prev`, restored it on undo and swept
leftover backups at startup.

## Decision

- **The restart stays deferred.** Torchsnap does not restart after a
  confirmed install. A running keep-awake session or an open view would be
  cut by it. The Gadgets page keeps the pending changes and the restart
  bar, and "Restart now" keeps the reopen marker.
- **No undo.** `GadgetInstaller::undo`, `UndoResult`, the undo rows of the
  pending transitions, the Undo button and the undo of the install port,
  model and adapter are removed. A user who regrets a replace or an
  uninstall installs the old archive again.
- **No backups.** A replace renames the new copy over `<id>.torchsnap`, an
  uninstall removes the archive, and no `.prev` file is written or swept.
  The old file stays readable for a gadget that holds it open, as it did
  with the backup.
- **`Reinstalled` stays.** An uninstall followed by an install of the same
  id keeps the uninstall marker, so the restart deletes the old data and
  loads the new archive on empty data. `Replaced` keeps the data, and the
  Gadgets page words the two differently.
- **The Gadgets page.** A row removed on restart shows no button in the
  trailing slot. Any other row with a pending change shows Uninstall, as
  it does without a change.

## Consequences

- A `.prev` file that an earlier build left in `gadgets/` is no longer
  touched.
