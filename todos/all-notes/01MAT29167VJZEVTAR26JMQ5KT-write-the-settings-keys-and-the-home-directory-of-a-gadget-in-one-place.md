---
title: "Write the settings keys and the home directory of a gadget in one place"
kind: refactor
component: backend
origin: review
tags: [cleanup, simplification]
---
# Write the settings keys and the home directory of a gadget in one place

Where a gadget's state is kept is a convention that several crates spell out on their own: the directory `gadget-home/<id>/`, the settings key `enabled.<id>` and the prefix `gadgets.<id>.`. If one place differs, an uninstall leaves state behind or a rename loses it, and nothing fails to compile. Two reviewers in the cleanup review of 2026-12-26 found this independently. It was read in the code and not tried.

## Today

The directory:

- `GadgetHost::build_provisioned_caps` in `crates/torchsnap-gadget-host/src/lib.rs`, twice, the second time with `sql/storage.sqlite3`
- `WasmGadgetBridge::new` in `crates/torchsnap-gadget-runtime/src/bridge/mod.rs`, for a value only tests read
- `InstallPaths::new` in `crates/torchsnap-install/src/paths.rs`

The keys:

- `crates/torchsnap-gadget-host/src/lib.rs`: `crash_hook`, `route_setting_key`, `initialize_and_start`, `retry_enable`, `shortcut_requests`
- `crates/torchsnap-base/src/settings/mod.rs`: `GadgetSettings::new`
- `crates/torchsnap-install/src/store.rs`: `strip_gadget_settings`; and `renamed_gadgets.rs`: `gadget_keys` and `renamed_key`. The two files select a gadget's keys with the same filter.
- `crates/torchsnap-app/src`: `models/gadgets.rs`, `windows/settings/pages/gadgets.rs`, `windows/settings/pages/gadget.rs`, `sources/gadget.rs`

## Proposal

`torchsnap_base::app_dirs::compile_cache_dir(app_cache_dir, &GadgetId)` already does this for the compile cache. Next to it:

```rust
pub fn gadget_home_dir(app_data_dir: &Path, id: &GadgetId) -> PathBuf
pub fn gadget_database_path(app_data_dir: &Path, id: &GadgetId) -> PathBuf
```

And in `torchsnap_base::settings`:

```rust
pub fn enabled_key(id: &GadgetId) -> String
pub fn gadget_key_prefix(id: &GadgetId) -> String
/// Whether `key` belongs to the gadget: its switch or one of its settings.
pub fn is_key_of(key: &str, id: &GadgetId) -> bool
```

`renamed_gadgets.rs` may pass plain strings for the old ids. Take `&str` there and not a second set of functions.

## Watch out for

- The migration `settings/migrations/gadget_keys_0_16.rs` keeps its literals. It describes what 0.16 wrote.
- The dot at the end of the prefix is what keeps `calculator` apart from `calc`. `keeps_the_keys_of_gadgets_whose_id_extends_the_stripped_one` checks it for the uninstall.
- Tests that check what is written to disk or to the settings should keep the literal. Otherwise a changed convention would pass them.

Done when `rg '"gadget-home"|"enabled\.|"gadgets\.\{'` over `crates/`, without tests and migrations, finds only the new functions.

Against it: the convention is stable and short, and each copy is one line.

Effort: small.

## Relations

- Relates to: [Decide whether each gadget gets its own config file](01KRXR0JNQCFBQCR7VDYMXSEAX-decide-whether-each-gadget-gets-its-own-config-file.md), which would change the keys and gets easier with them in one place
