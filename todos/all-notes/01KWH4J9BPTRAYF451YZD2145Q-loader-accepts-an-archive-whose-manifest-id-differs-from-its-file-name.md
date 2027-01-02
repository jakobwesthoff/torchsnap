---
title: "Loader accepts an archive whose manifest id differs from its file name"
kind: bug
component: gadget-host
impact: low
tags: [security]
---
# Loader accepts an archive whose manifest id differs from its file name

A gadget's id comes from the manifest inside its archive, and uninstalling looks for the file by that id. A hand-placed `old-id.torchsnap` that holds the id `new-id` therefore loads and cannot be uninstalled for good. Placing it needs same-user write access to the app data directory, so the impact is low, and it is a correctness and robustness gap.

The id itself is checked: the loader refuses a gadget of the User root under the id of a bundled gadget, whether or not the bundled copy loads, and under the old id of a renamed gadget (`check_allowed` in `crates/torchsnap-gadget-host/src/loading/loader.rs`, ADR 0072).

## Problem

Read in the code, not reproduced (2026-12-31). The file stem only settles which of an archive and a directory of one name loads (`scan_gadget_entries` in `crates/torchsnap-gadget-host/src/loading/discovery.rs`), and the loader never compares it with the manifest id. Uninstalling `new-id` looks for `gadgets/new-id.torchsnap` and the directory of that name (`remove_user_gadget` in `crates/torchsnap-install/src/archive_ops.rs`). It finds neither, cleans up the gadget's state and logs a warning (`crates/torchsnap-install/src/lib.rs`). The stray archive stays, so the gadget comes back at the next start with fresh data.

## Impact

Severity low, for the reason above: who can place the file can do far more.

## Suggested fix

1. For the User root, skip an archive whose file stem differs from its manifest id, with an error record. This restores the mapping from file name to id that uninstalling relies on.
2. Add the note on symlinks (`remove_dir_all` removes a symlink itself rather than following it, std behaviour since Rust 1.58.1, verified with a probe) to the `remove_dir_all` call in `remove_user_gadget` as well. `process_uninstall_markers` carries it already.

Test in `crates/torchsnap-gadget-host/src/loading/loader_tests.rs`: `old-id.torchsnap` holding the id `new-id` is skipped.
