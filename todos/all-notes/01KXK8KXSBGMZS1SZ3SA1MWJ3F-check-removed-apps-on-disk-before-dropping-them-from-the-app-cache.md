---
title: "Check removed apps on disk before dropping them from the app cache"
kind: improvement
component: gadgets
origin: incident
---

# Check removed apps on disk before dropping them from the app cache

A successful refresh replaces the app launcher's in-memory app list wholesale with whatever discovery returns. When Spotlight silently drops entries, apps that are still installed vanish from the launcher and their icons are deleted. Checking the bundle path of each vanished entry tells a real uninstall apart from an index dropout.

## Proposal

Discussed 2026-07-15. A cheap filesystem check can tell a genuine uninstall from an index dropout, because `DiscoveredApp` carries the bundle path in its `path` field (`crates/torchsnap-builtin-gadgets/src/platform/app_discovery.rs`).

1. Diff the current list against the fresh discovery result.
2. For every entry that disappeared, check that its `path` still exists.
   - Path gone: a genuine uninstall (or move). Drop the entry.
   - Path still exists: an index dropout. Keep the entry and log a `log::warn!` record naming it.

An app that was moved or renamed loses its old path and is correctly dropped. Its new location is only found once the index (or a fallback scan) picks it up. The incident behind this is described in the directory-scan fallback todo, see Relations.

## Where

Both `Ok` paths of `crates/torchsnap-builtin-gadgets/src/app_launcher.rs` replace the list: the refresh thread in `maybe_trigger_background_refresh` and `enable`. Each runs `extract_icons` and then `icon_cache.cleanup("app-launcher", &valid_keys)`, so a kept entry has to be in the list `extract_icons` sees, or cleanup deletes its icon. `enable` replaces an empty list, so the check matters only for the refresh thread, unless a persisted list is served at start (see the persistence todo).

## Tests

With the module's `ScriptedDiscovery` and a temp directory holding a fake bundle: a first discovery lists apps A and B, the next only A; B stays while its path exists and is dropped once the path is removed; B's icon survives the refresh in which it was kept.

## Relations

- Relates to: [Add a directory-scan fallback when Spotlight results are implausible](01KXK8KXSAED0AH2Q0Z6EAMHG2-add-a-directory-scan-fallback-when-spotlight-results-are-implausible.md), the incident this check guards against.
- Relates to: [Decide whether the discovered app list persists across restarts](01KXJDZ6QYCN1WDPAWM0RD0W75-decide-whether-the-discovered-app-list-persists-across-restarts.md), a persisted list served at start needs the same check.
