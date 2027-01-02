---
title: "Install, uninstall and reload gadgets without an app restart"
kind: feature
component: gadget-host
status: needs-discussion
tags: [migration]
---
# Install, uninstall and reload gadgets without an app restart

Hot install, hot uninstall and hot reload all need the same infrastructure: a runtime gadget-registration API on `GadgetHost`, because core freezes the gadget set after start.

It would replace the restart-based flow of ADR 0018 as it runs in the GPUI app today. An install, update or uninstall is recorded as a pending change by `crates/torchsnap-install/src/` and applies on the next start. The Gadgets page of Settings (`crates/torchsnap-app/src/windows/settings/pages/gadgets.rs`) labels such a gadget "Installs on restart", "Updates to <version> on restart" or "Removed on restart", and the restart bar (`crates/torchsnap-app/src/windows/settings/install/bars.rs`) offers "Restart now". `InstallPort` (`crates/torchsnap-app/src/ports/install.rs`) documents the reason: "core's set of loaded gadgets is frozen after start". That flow is the known-good fallback this work would replace.

## The three capabilities

- **Hot install.** A user drops a `.torchsnap` into the install area or picks one. After the review the host registers the gadget, instantiates it and shows it in the launcher and in Settings without a restart. The restart bar then has nothing to offer for installs.
- **Hot uninstall.** A user uninstalls a user gadget. The host disables it, drops the WASM instance, closes the SQLite connection, unregisters its global shortcuts, stops its timers, removes the archive and `gadget-home/<id>/`, and strips its settings keys.
- **Hot reload (developer).** In debug builds only: a filesystem watcher covers the Dev root (`gadgets/`, see `enumerate_search_roots` in `crates/torchsnap-gadget-host/src/loading/discovery.rs`) and dev gadgets installed as directories in the user root. On a change to `manifest.toml` or the `.wasm` artifact, the host invalidates the compile cache for that id (`crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs`, ADR 0017), replaces the running instance and tells the UI. Gadget-author productivity depends on this. No watcher exists today.

## Shared infrastructure

- **Runtime registration API on `GadgetHost`.** `register_with_caps` and `initialize` take `&mut self` (`crates/torchsnap-gadget-host/src/gadget_host.rs`), and the app shares the host through an `Arc` after start. It needs interior mutability (an `RwLock` around the gadget map or similar) and `register`, `unregister` and `replace_instance` callable after start.
- **Lifecycle hooks.** A clean `disable`, then dropping the instance, the `WasmGadgetBridge`, the SQL connection, the timers and the shortcuts. Each needs an explicit teardown path. The move to gadget lanes (ADR 0044) built most of the turn-off half: `begin_shutdown` closes the lane, `disable_by` waits for or cuts the running call, and `drop_lane` closes the lane and calls `GuestTarget::shutdown`, which stops the gadget's `Sub::every` timers and cancels its requests (`RequestTable::cancel_all`). The first three are in `crates/torchsnap-gadget-runtime/src/bridge/`, `shutdown` in `guest_lane.rs` next to it. Unregistering the slot, closing the SQL connection for good and removing the shortcuts are still missing.
- **Compile-cache invalidation** keyed by gadget id, so a reload re-reads the WASM bytes from disk.
- **Timer coordination.** The gadget's `Sub::every` timers must stop before a reload or uninstall, otherwise a stale instance keeps firing. `drop_lane` already does this for a turn-off (`GuestTarget::shutdown` stops all timers). `begin_shutdown` only closes the lane, so a fire after it queues nothing, but the timers stop with `drop_lane`.
- **Prefix ownership.** Since ADR 0044 the host keeps a prefix owner table (`prefix_owners` in `crates/torchsnap-gadget-host/src/search/prefixes.rs`: bundled gadget wins, else the one that started first); registering or removing a gadget at runtime has to recompute it.
- **UI updates.** The launcher drops the results of an unloaded gadget. The Gadgets page and the per-gadget settings pages, which Settings builds from the manifest (ADR 0015), have to appear, disappear and rebuild while the window is open.
- **Settings coherence.** Uninstall removes the keys. Reload preserves them, so gadget state survives an iteration cycle.
- **SQLite handle lifecycle.** Reload reopens the same database. Uninstall closes the connection before deleting files.

## Open risks

- **In-flight searches.** Results streaming from a gadget that is being unloaded need a cancel path. Do not block on stale senders.
- **Long-running gadget work** (spawned work, pending timer ticks, WASM instances waiting on a host call) has to be told to cancel, not abandoned. The cut of ADR 0044 covers a guest call, a WASI wait and an SQL statement; a single SQLite function call and a call that ignores the cut are left behind (ADR 0045, 0044).
- **File watcher debouncing.** Build pipelines write files in bursts (copy `.wasm`, then touch `manifest.toml`). The watcher must debounce and coalesce, so no reload runs mid-build.
- **Reload during enable.** A reload that fires while the gadget is in `enable()` has to serialize reliably.
