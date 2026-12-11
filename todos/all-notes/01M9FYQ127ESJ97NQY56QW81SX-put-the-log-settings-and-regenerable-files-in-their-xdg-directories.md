---
title: "Put the log, settings and regenerable files in their XDG directories"
kind: bug
component: backend
status: needs-discussion
origin: discussion
tags: [logging, linux]
---
# Put the log, settings and regenerable files in their XDG directories

`AppDirs` (`crates/torchsnap-base/src/app_dirs.rs`, `resolve_in`) already takes home, cache, data and config from the `dirs` crate, which gives the XDG answers on Linux and today's paths on macOS. Four files sit in the wrong place on Linux, two of them on macOS too. Found in the survey of 2026-12-10 (`docs/linux-port/release-gap.md`).

## Problem

Read in the code on 2026-12-10, not run on Linux.

- The log directory is `home_dir.join("Library/Logs/Torchsnap")` on every system, so Linux writes into a `Library` folder in the home directory, and the Developer settings page shows that path. `dirs` has no log directory.
- `settings.json` lies in the app data directory (`adapters/core.rs`, fed `app_data_dir`), which on Linux is `~/.local/share`, not `~/.config`. On macOS both are Application Support.
- The compiled gadget cache (`compile-cache` below `gadget-home`, `gadget-runtime`'s `cached_component.rs`) is regenerable but lives in the data directory, on both systems.
- `crash.log` (`crates/torchsnap-app/src/crash.rs`) lies in the app data directory, on both systems.

## Decisions

- 2026-12-10, Jakob: the folder below every XDG root is `app.torchsnap`, the same identifier as on macOS.
- 2026-12-10, Jakob: `settings.json` moves to the config directory through a new `AppDirs` field; the macOS path stays the same file.
- 2026-12-10, Jakob: the log directory is one `cfg` inside `AppDirs`: `~/Library/Logs/Torchsnap` on macOS, `dirs::state_dir()` joined with the folder name elsewhere.
- 2026-12-10, Jakob: `compile-cache` and `crash.log` move in this work too, on macOS as well.
- 2026-12-10, Jakob: before implementing, he reviews an overview of the structure and names.
- 2026-12-10, Jakob, after the overview: `crash.log` and `crash.seen` go to the log directory on every system (`~/Library/Logs/Torchsnap` on macOS). A profile keeps `settings.json` in `<profile>/config/app.torchsnap`. No migration code: old files stay where they are, and the CHANGELOG entry names the old paths a user may delete (`gadget-home/<id>/compile-cache`, `crash.log` and `crash.seen` in the app data dir).

## Open questions

- Whether uninstalling a gadget removes its `compile-cache/<id>` from the cache dir too. It takes a cache dir in `InstallPaths` (`crates/torchsnap-install/src/paths.rs`), which has two callers in production code (`crates/torchsnap-app/src/adapters/install.rs`) and about fifteen in tests. Jakob wants to discuss it.

## Done when

- A test asks `AppDirs` for the Linux directories and fails on the macOS log path.
- The doc comment at the top of `crates/torchsnap-app/src/file_log.rs`, which names the macOS path, is fixed.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
