---
title: "Let an installed gadget whose manifest no longer loads be removed and restored"
kind: bug
component: gadget-host
origin: review
tags: [gpui-rewrite]
---
# Let an installed gadget whose manifest no longer loads be removed and restored

Found in the sonnet diff review of the manifest item (2026-11-21, merged as 2a723d7c). The stricter manifest rules (a `version` must be semver, an unknown `[permissions]` key refuses the manifest) can turn a gadget that installed before into one that no longer loads. Two gaps then show, both read in the code, not reproduced.

## Problem

1. Such a gadget cannot be uninstalled in the app. It is not registered at start, so `decide_uninstall(None, None, ..)` in `crates/torchsnap-core/src/gadget_install/decision.rs` (around line 228) rejects with "unknown gadget id", and `uninstall` in `gadget_install/mod.rs` (around line 451) stops there. The card shows the load failure; the only way out is installing a newer version, or deleting the archive by hand.
2. Installing over it takes the fresh-install path: `install_staged` calls `publish_fresh`, which overwrites `<id>.torchsnap` without a `.prev` backup. Undoing that install then reaches `PendingChange::Installed` with no backup (`gadget_install/mod.rs` around lines 376-388) and removes the archive entirely. The gadget's data directory stays (a test pins that).

Neither is new behaviour: any load failure acts this way. The new rules make the state easier to reach.

## Suggested fix

- Allow uninstall when nothing is registered under the id but its archive exists on disk.
- In the fresh path, keep an existing archive as the backup, so an undo restores it.
- The CHANGELOG and ADR 0127 name installing a newer version as the remedy; add uninstall there once it works.
