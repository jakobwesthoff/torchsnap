# 37. Apply installs, replaces and uninstalls at the next start

Date: 2026-04-17

## Status

Accepted

## Context

Users can install gadgets of their own (ADR 36), replace one with another
version (ADR 38), and uninstall it again. All of this happens in the
settings while Torchsnap runs, and the gadget concerned often runs as well.

Torchsnap loads its gadgets when it starts. After that, no gadget joins or
leaves until the app is started again. So there has to be a rule for what
happens to a change that the user makes in between.

## Decision

**A change takes effect at the next start.** Torchsnap puts the new file in
its place or removes the old one right away. But a gadget that runs goes on
in its old version until the restart, and a new one does not run before it.

**Torchsnap does not restart by itself.** A restart would cut off what is
going on, such as an open view or a session that keeps the computer awake.
So the Gadgets page of the settings shows each waiting change at its gadget,
such as "Removed on restart". As long as one is waiting, the page also
offers "Restart now". After that restart, Torchsnap opens the page again, so
that the user sees the result.

**An uninstall deletes the gadget's data at the next start.** Until then the
gadget may still run and write to its data. So the uninstall only leaves a
marker, the file `.<id>.uninstall` in the folder of the user's gadgets. The
next start finds it and deletes everything kept for the gadget: its data,
its compiled code, its cached icons, its settings and its usage history. It
does this before any gadget loads, so nothing uses these files yet.

The marker goes last. If something can't be deleted, the marker stays and
the next start tries again.

**An uninstall followed by an install is not a replace.** If the user
uninstalls a gadget and installs it again before the restart, the marker
stays. The gadget then starts with empty data. A replace keeps the data. The
Gadgets page words the two differently, as "Reinstalls" and "Updates to".

**There is no undo.** A user who regrets a replace or an uninstall installs
the old archive again.

## Consequences

- The data of an uninstalled gadget stays on the disk until the next start.
- What the host keeps for a gadget in a new place has to be deleted in
  `process_uninstall_markers` in `crates/torchsnap-install/` too. Otherwise
  it outlives the gadget.
