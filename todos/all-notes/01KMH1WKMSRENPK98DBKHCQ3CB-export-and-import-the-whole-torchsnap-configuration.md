---
title: "Export and import the whole torchsnap configuration"
kind: feature
component: backend
---
# Export and import the whole torchsnap configuration

Users switching machines, reinstalling, or backing up should be able to
export and restore their entire torchsnap configuration.

## What needs to be exportable

Where the data lives today (`AppDirs` in
`crates/torchsnap-base/src/app_dirs.rs`, checked 2026-12-26). On macOS
`app_data_dir` and `app_config_dir` are the same directory,
`~/Library/Application Support/app.torchsnap`. On Linux they are two, both
under the XDG directories, so an export has to read both:

- **Settings**: `settings.json` in `app_config_dir`, every user preference including the
  global shortcut, the gadget shortcuts and the gadgets' own settings
  under `gadgets.<id>.*` and `enabled.<id>`.
- **Frecency data**: `frecency.sqlite3` in `app_data_dir`
  (`FrecencyStore::open` in `crates/torchsnap-gadget-services/src/host_api/frecency/mod.rs`),
  the usage history that drives result ranking. Without it a fresh
  install feels like starting over.
- **Gadget data**: each gadget's directory `gadget-home/<id>/` with its
  SQLite database, for example the calculator's history.
- **Clipboard history**: the native clipboard gadget keeps it in
  `sql/clipboard.sqlite3` and large entries as files beside it
  (`crates/torchsnap-builtin-gadgets/src/clipboard/storage.rs`). It is the
  most sensitive part of an export.
- **Installed gadgets**: the archives in `app_data_dir/gadgets/`
  (`crates/torchsnap-install/src/paths.rs`), or a list of
  them so they can be fetched again on import.
- **Pinned items / favorites**: if pinning is ever built.

The theme follows the OS and there are no user themes, so nothing
theme-related needs exporting.

## Export format

- Single archive file (`.torchsnap-backup` or `.zip`)
- Contains JSON/TOML config files in a known directory structure
- Version field in the archive for migration compatibility
- Human-readable where possible so users can inspect/edit

## Import behavior

- Validate archive structure and version before applying
- Merge vs replace strategy: should importing overwrite all
  settings or merge with existing? Probably offer both.
- Handle missing gadgets gracefully (import settings but warn
  that gadget X is not installed)
- Handle version differences (older export → newer app) with
  migration logic

## UX

- Settings panel: "Export Data" and "Import Data" buttons
- Built-in launcher commands: "Export settings", "Import settings"
- Drag-and-drop import of `.torchsnap-backup` files?
- Confirmation dialog before import overwrites existing data

## Privacy

- Export should warn if it contains sensitive data (API keys,
  clipboard history with passwords)
- Option to exclude specific categories from export
- Never include system credentials or keychain data
