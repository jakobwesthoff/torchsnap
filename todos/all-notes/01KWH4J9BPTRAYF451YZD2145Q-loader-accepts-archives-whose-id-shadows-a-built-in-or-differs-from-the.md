---
title: "Loader accepts archives whose id shadows a built-in or differs from the file name"
kind: bug
component: gadget-host
impact: low
tags: [security]
---
# Loader accepts archives whose id shadows a built-in or differs from the file name

The install pipeline checks gadget ids, but the startup loader does not repeat that check against the native built-in gadgets. A hand-placed archive can therefore register under a built-in's id, and uninstalling it can wipe that built-in's storage. An archive whose manifest id differs from its file name also breaks the file-name-to-id mapping that uninstall relies on. Every precondition needs same-user write access to the app data directory, so the impact is low, and it is a correctness and robustness gap.

The ids of the bundled gadgets (`gadgets/bundled.toml`) are already reserved: the loader refuses a gadget of the User root under such an id, whether or not the bundled copy loads (`38badd0f7`, `5306bb92a`; `bundled_gadget_ids` and the collision rule in `crates/torchsnap-gadget-host/src/gadget_loader.rs`), and `decide_install` refuses it too. The loader also refuses a user gadget under the old id of a renamed gadget (ADR 0072, `renamed_to` in `crates/torchsnap-base/src/renamed_gadgets.rs`). This todo covers the two gaps that remain.

## Problem
Read in the code, not reproduced. Rechecked on 2026-12-26: the ids of the native gadgets are not reserved, `register_with_caps` still pushes the slot without a duplicate check, and `gadget_sources()` is still a `HashMap` built from the slots.

The install pipeline (ADR 0018) rejects ids of built-in, bundled, and dev gadgets. It installs only from a staged copy, and the startup load re-validates every archive (`ArchiveSource::open` runs the zip parse, `Manifest::parse` with the `GadgetId` charset check, and the path guard). The loader itself does not repeat the id check for native ids, so a file that lands in `<app_data_dir>/gadgets/` without going through the install pipeline is not held to it. Placing a file there by hand is enough. No race is needed.

### Native built-in id shadowing

Built-in gadgets register first, and `register_with_caps` (`GadgetHost` in `crates/torchsnap-gadget-host/src/lib.rs`) pushes a slot without a duplicate check. `loaded_ids` in `load_wasm_gadgets` (`crates/torchsnap-gadget-host/src/gadget_loader.rs`) starts empty, so it only deduplicates WASM gadgets among themselves. An archive whose manifest id equals a native built-in id (for example `app-torchsnap-clipboard-manager`) therefore registers a second slot with that id.

`gadget_sources()` (`GadgetHost` in `crates/torchsnap-gadget-host/src/lib.rs`) collects slots into a `HashMap`, where the later user slot wins. `RegisteredGadgets::from_host` is built from that map, so the install and uninstall decisions see the id as a user gadget. Uninstall is allowed, and the next startup deletes `gadget-home/<built-in-id>/` and the settings keys of the built-in. Meanwhile, `find`-based routing returns the built-in (first slot), while queries iterate both slots.

### File name and manifest id can differ

The runtime id comes from the manifest inside the archive. The file stem is only used for archive-over-directory shadowing (`crates/torchsnap-gadget-services/src/gadget_source/discovery.rs`). A hand-placed `old-id.torchsnap` containing id `new-id` loads as `new-id`. Uninstalling `new-id` looks for `gadgets/new-id.torchsnap`, finds nothing to move aside (the uninstall logs this), and the gadget comes back on the next start with fresh data.

## Impact

Severity low. Every precondition is same-user write access to the app data directory, which already allows far more. It is a correctness and robustness gap. Uninstall can wipe a built-in's storage, and routing becomes inconsistent.

## Suggested fix

1. Seed `loaded_ids` in `load_wasm_gadgets` with the ids already registered on the host, or make `register_with_caps` reject a duplicate id, reusing the reserved-id check that now covers the bundled ids. Log the skipped archive.
2. For the user root, skip an archive whose file stem differs from its manifest id, with an error log. This restores the file-name-to-id mapping that uninstall relies on.
3. Add the symlink-safety note (`remove_dir_all` removes a symlink itself rather than following it, std behaviour since Rust 1.58.1, verified with a probe) to the `remove_dir_all` call in `remove_user_gadget` (`crates/torchsnap-install/src/archive_ops.rs`) as well. `process_uninstall_markers` there carries it already.

Tests in `crates/torchsnap-gadget-host/src/gadget_loader_tests.rs`: an archive in the user root whose manifest id is `app-torchsnap-clipboard-manager` is skipped with an error record and leaves one slot for that id; `old-id.torchsnap` holding id `new-id` is skipped.
