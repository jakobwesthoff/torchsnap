---
title: "Check removed apps on disk before dropping them from the app cache"
kind: improvement
component: gadgets
origin: incident
---

# Check removed apps on disk before dropping them from the app cache

A successful list replaces the App Launcher's applications wholesale with
whatever discovery returns. When Spotlight silently drops entries,
applications that are still installed vanish from the launcher and their
icons are deleted. Checking the path of each vanished entry tells a real
uninstall apart from an index dropout.

## Proposal

Discussed 2026-07-15. A cheap filesystem check can tell a genuine uninstall
from an index dropout, because a discovered application carries its path.

1. Diff the current list against the fresh discovery result.
2. For every entry that disappeared, check that its `path` still exists.
   - Path gone: a genuine uninstall (or move). Drop the entry.
   - Path still exists: an index dropout. Keep the entry and log a `log::warn!` record naming it.

An app that was moved or renamed loses its old path and is correctly dropped. Its new location is only found once the index (or a fallback scan) picks it up. The incident behind this is described in the directory-scan fallback todo, see Relations.

## Where

The host's `launchables` adapter,
`crates/torchsnap-app/src/adapters/launchables.rs`: `list` removes the icons
of everything it did not find before it answers, so a kept entry has to be in
what the scan returns. The gadget then gets it like any other. Its own files
are out of reach for the gadget, which has no filesystem grant.

## Tests

With the platform fake and a temporary directory that stands for a bundle: a
first list holds applications A and B, the next scan only A. B stays while its
path exists and goes once the path is removed, and B's icon survives the list
in which it was kept.

## Relations

- Relates to: [Add a directory-scan fallback when Spotlight results are implausible](01KXK8KXSAED0AH2Q0Z6EAMHG2-add-a-directory-scan-fallback-when-spotlight-results-are-implausible.md), the incident this check guards against.
- Relates to: [Decide whether the discovered app list persists across restarts](01KXJDZ6QYCN1WDPAWM0RD0W75-decide-whether-the-discovered-app-list-persists-across-restarts.md), a persisted list served at start needs the same check.
