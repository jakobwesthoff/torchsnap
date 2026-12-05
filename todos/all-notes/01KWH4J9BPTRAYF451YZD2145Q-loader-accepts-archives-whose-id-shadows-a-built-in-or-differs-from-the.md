---
title: "Loader accepts archives whose id shadows a built-in or differs from the file name"
kind: bug
component: gadget-host
impact: low
tags: [security]
---
# Loader accepts archives whose id shadows a built-in or differs from the file name

The install pipeline checks gadget ids, but the startup loader does not repeat that check across the roots. A hand-placed archive can therefore register under a built-in's id, and uninstalling it can wipe that built-in's storage. An archive whose manifest id differs from its file name also breaks the file-name-to-id mapping that uninstall relies on. Every precondition needs same-user write access to the app data directory, so the impact is low, and it is a correctness and robustness gap.

## Problem
Read in the code, not reproduced. Rechecked on R3's branch `rw-r3async`
(2026-11-20): `loaded_ids` still starts empty, `register_with_caps`
still pushes the slot without a duplicate check, and `gadget_sources()`
is still a `HashMap` built from the slots.

The install pipeline (ADR 0051) rejects ids of built-in, bundled, and
dev gadgets. It installs only from a staged copy, and the startup load
re-validates every archive (`ArchiveSource::open` runs the zip parse,
`Manifest::parse` with the `GadgetId` charset check, and the path
guard). The loader itself does not repeat the id check, so a file that
lands in `<app_data_dir>/gadgets/` without going through the install
pipeline is not held to it. Placing a file there by hand is enough. No
race is needed.

### Built-in id shadowing

`loaded_ids` in `load_wasm_gadgets` (`crates/torchsnap-core/src/gadget_loader.rs`) starts empty, so
it only deduplicates WASM gadgets among themselves. Built-in gadgets
register first, and `register_with_caps` (`GadgetHost` in `crates/torchsnap-core/src/gadget_host.rs`) pushes
a slot without a duplicate check. An archive whose manifest id equals a
built-in id (for example `clipboard-manager`) therefore registers a
second slot with that id.

`gadget_sources()` (`GadgetHost` in `crates/torchsnap-core/src/gadget_host.rs`) collects slots into a
`HashMap`, where the later user slot wins. `RegisteredGadgets::from_host`
is built from that map, so the install and uninstall decisions see the
id as a user gadget. Uninstall is allowed, and the next startup deletes
`gadget-home/<built-in-id>/` and the settings keys of the built-in.
Meanwhile, `find`-based routing returns the built-in (first slot), while
queries iterate both slots.

### File name and manifest id can differ

The runtime id comes from the manifest inside the archive. The file
stem is only used for archive-over-directory shadowing
(`crates/torchsnap-core/src/wasm/discovery.rs`). A hand-placed `old-id.torchsnap` containing id
`new-id` loads as `new-id`. Uninstalling `new-id` looks for
`gadgets/new-id.torchsnap`, finds nothing to move aside (the uninstall
logs this), and the gadget comes back on the next start with fresh
data.

### Checked and sound

- `remove_dir_all` on `gadget-home/<id>/` removes a symlink itself
  rather than following it (std behaviour since Rust 1.58.1). This was verified
  with a probe. Ids are `[a-z0-9-]`, so there is no traversal. The startup
  cleanup documents this (the doc comment of the startup cleanup in `crates/torchsnap-core/src/gadget_install/archive_ops.rs`).
- Gadgets have no WASI filesystem, and `FilesystemCap` is read-only. A
  granted command whose arguments name a path in `gadget-home/<id>/`
  could plant symlinks there, which `remove_dir_all` does not follow.

### Settled for bundled ids (2026-11-29)

The ids of `gadgets/bundled.toml` are reserved now: the loader refuses a
gadget of the User root with such an id, whatever the bundled copy did,
and `decide_install` refuses it too. What is left is the built-in
(native) ids, which the reserved list does not hold, and the file name
that differs from the manifest id. Suggested fix 1 can reuse the
reserved-id check for the built-in ids, and 2 stays as written.

## Impact

Severity low. Every precondition is same-user write access to the app
data directory, which already allows far more. It is a correctness
and robustness gap. Uninstall can wipe a built-in's storage, and routing
becomes inconsistent.

## Suggested fix

1. Seed `loaded_ids` in `load_wasm_gadgets` with the ids already
   registered on the host, or make `register_with_caps` reject a
   duplicate id. Log the skipped archive.
2. For the user root, skip an archive whose file stem differs from its
   manifest id, with an error log. This restores the file-name-to-id
   mapping that uninstall relies on.
3. Add the symlink-safety note to the `remove_dir_all` call in
   `archive_ops::remove_user_gadget` (`crates/torchsnap-core/src/gadget_install/archive_ops.rs`) as well.

Tests in `gadget_loader.rs`: an archive in the user root whose
manifest id is `clipboard-manager` is skipped with an error record and
leaves one slot for that id; `old-id.torchsnap` holding id `new-id` is
skipped.
