---
title: "Show app index statistics and repair help in app-launcher settings"
kind: feature
component: gadgets
origin: incident
---

# Show app index statistics and repair help in app-launcher settings

After the 2026-07-15 missing-apps incident, the app-launcher gadget should
get a settings surface that makes the state of the application index
visible and repairable by the user. The request came after the incident
described in the directory-scan fallback todo.

Done since 2026-11-29: the force refresh. Commit `d039b7a30` added a
"Rescan applications" action item with the button "Rescan now" to the page
(`settings_page` in `crates/torchsnap-builtin-gadgets/src/app_launcher.rs`).
It runs a discovery at once and replies "Found N applications". It waits
for a discovery that runs instead of starting beside it. The statistics,
the time display and the help text below are not built (checked
2026-12-01).

## Requested contents

- Index statistics (e.g. number of discovered applications).
- A "last indexed" time display. The gadget already tracks this as
  `last_refresh_unix_seconds: Arc<AtomicI64>` on `AppLauncherGadget`
  (`crates/torchsnap-builtin-gadgets/src/app_launcher.rs`). It only needs to be
  exposed.
- Help text describing how to repair a damaged Spotlight index when the
  numbers look implausible. Discovery uses `mdfind`, and
  `sudo mdutil -E /` erases and rebuilds the volume's Spotlight index.

## Repair knowledge for the help text (validated 2026-07-15)

All of the following was exercised on a real corrupt index (macOS 26.5.1)
during the missing-apps incident:

- **Detecting a broken store.** `mdutil -s` reporting "Indexing enabled."
  says nothing about store health. It reflects only the on or off setting.
  On the affected machine the Data-volume store returned zero results for
  every query while the status showed enabled. Reliable health signals:
  - Compare an `mdfind` app query against the actual contents of
    `/Applications` (the plausibility check in "Add a directory-scan
    fallback when Spotlight results are implausible").
  - The unified log. `mds` logged
    `Bad checksum on fetch attributes reply from store` when queries
    hit the corrupt store
    (`log show --predicate 'process == "mds"'`).
- **The Spotlight UI is not a valid health check.** Application results
  in the Spotlight UI come from the LaunchServices registry, not the volume
  metadata store. The UI kept finding apps that `mdfind` could not. Help
  text must not tell users "check if Spotlight finds it" as a diagnostic.
- **Repair command and targeting.** The rebuild must target the
  volume-group root:

      sudo mdutil -E /

  Running `mdutil -E` against `/System/Volumes/Data` directly failed with
  `Error: unable to perform operation. (-405) / Error: unknown indexing
  state.` even though the corruption lives on the Data volume. Status
  queries against the Data mount also show `unknown indexing state` while
  the rebuild is in progress.
- **Success looks unremarkable.** `mdutil -E /` prints just
  `Indexing enabled.`. That is the success output (the state after
  scheduling the erase), not a no-op.
- **Verifying the rebuild.** Within minutes of the erase, a dozen
  `mdworker_shared` processes ran at 20-50% CPU, and
  `mdfind "kMDItemContentType == 'com.apple.application-bundle'"` went
  from 1 to 67 results under `/Applications/`. Full-disk content indexing
  continues longer, but app bundles appeared early.
- **torchsnap-side recovery.** No app action is needed. The next background
  refresh after the store is repopulated picks the apps up
  (`REFRESH_INTERVAL_SECS = 300`), and the "Rescan now" button forces
  immediate re-discovery without a restart.
- **Escalation options (discussed, not exercised, because the plain rebuild
  sufficed):** cycling `sudo mdutil -i off /` and `sudo mdutil -i on /` to
  rewrite the store configuration; granting the terminal Full Disk Access;
  removing `/System/Volumes/Data/.Spotlight-V100` and restarting `mds` via
  `launchctl kickstart -k system/com.apple.metadata.mds`. Verify these
  before putting them into user-facing help text.

## Root-cause background (this incident)

The corruption traced to the macOS 26.5.1 update (installed 2026-06-19, per
`/Library/Receipts/InstallHistory.plist`). The Data volume's scan base time
was reset at update time, and the store that the rebuild produced was
corrupt (bad-checksum reads, zero query results). No unclean shutdown or
kernel panic was involved. Useful context for the help text: an OS update
alone can silently break the index that app discovery depends on.

## Where it goes

Settings pages are data (ADR 0015). The page is `settings_page()` in
`crates/torchsnap-builtin-gadgets/src/app_launcher.rs`; it holds only the
rescan `Item::Action` so far. The statistics are an `Item::Stats` that the
gadget answers in a `stats` method, as the clipboard gadget does
(`crates/torchsnap-builtin-gadgets/src/clipboard/settings_page.rs` and
`stats` in `clipboard/mod.rs`). The "last indexed" time reads
`last_refresh_unix_seconds`, which `replace_apps` stamps. A `note` item
carries the help text.

## Relations

- Relates to: [Add a directory-scan fallback when Spotlight results are implausible](01KXK8KXSAED0AH2Q0Z6EAMHG2-add-a-directory-scan-fallback-when-spotlight-results-are-implausible.md), the incident that motivates the index statistics and the repair help.
