---
title: "Replace mdfind polling with a live NSMetadataQuery for macOS app discovery"
kind: feature
component: platform
status: needs-discussion
origin: incident
---

# Replace mdfind polling with a live NSMetadataQuery for macOS app discovery

macOS app discovery is a one-shot `mdfind` call, which the app launcher
repeats at most every five minutes, triggered by searches. A live
`NSMetadataQuery` would converge as the index warms up and would remove
the polling. The implementation plan below is proposed, not yet discussed
or decided.

Related: a persisted last-known-good list and this live query compose.
The persisted list covers the instant between app start and the query's
first gathering results.

## Problem

macOS app discovery is a one-shot `mdfind` subprocess call
(`MacAppDiscovery::applications` in `crates/torchsnap-platform/src/macos/app_discovery.rs`, query
`kMDItemContentType == 'com.apple.application-bundle'`), pulled by the
app-launcher gadget at startup and then at most every 5 minutes,
triggered only by searches
(`REFRESH_INTERVAL_SECS` and `maybe_trigger_background_refresh` in
`crates/torchsnap-builtin-gadgets/src/app_launcher.rs`).

Observed on 2026-07-15 (macOS 26.3.1): the machine booted at 09:46:57,
torchsnap auto-started at 09:47, and its startup discovery returned
only 82 apps: exclusively system-volume apps (Safari,
`/System/Applications`, CoreServices). All 94 third-party apps in
`/Applications` and `~/Applications` were missing, because Spotlight was
not yet serving complete Data-volume results that soon after boot. The
partial list was published as authoritative, and the icon cache deleted
the 94 "orphaned" icons. A background refresh at 10:06 found the full
176 apps and re-extracted the icons. The same process got both results,
which rules out permissions and TCC. The only variable was the time since
boot. There is no public "index warm" signal to wait on: `mdutil -s`
reported "Indexing enabled." during the incident window as well as after
recovery.

## Why NSMetadataQuery

`NSMetadataQuery` is the framework-level interface to the same Spotlight
index, but as a **live query** (per Apple's documentation, linked from the
objc2 bindings). It runs an initial gathering phase that ends with
`NSMetadataQueryDidFinishGatheringNotification`. Afterwards it keeps
posting `NSMetadataQueryDidUpdateNotification` with added, changed and
removed item deltas as the index changes.

This dissolves the boot race instead of working around it. Results that
Spotlight discovers late arrive as update notifications, so the launcher's
list converges automatically. It also makes app installs and uninstalls
appear within seconds, and it removes the 5-minute polling refresh
entirely.

## Validated technical grounding (all against the locked dependency set)

`objc2-foundation` 0.3.2 is already a dependency of `torchsnap-platform`
(`crates/torchsnap-platform/Cargo.toml`, `objc2-foundation = "0.3"` with
default features). Those default features already include `NSMetadata`,
`NSMetadataAttributes`, `NSPredicate`, `NSArray`, `NSNotification`,
`NSOperation` and `block2`, so no feature change is needed. `block2` 0.6 is
already a direct macOS dependency of `torchsnap-platform` (read 2026-11-20),
so the block-based observers need no new crate.

Verified present in the 0.3.2 bindings
(`src/generated/NSMetadata.rs`, `src/generated/NSMetadataAttributes.rs`):

- `NSMetadataQuery` with `setPredicate:`, `setSearchScopes:`,
  `setOperationQueue:`, `startQuery`, `stopQuery`, `isGathering`,
  `enableUpdates`, `disableUpdates`, `results`.
- Notifications: `NSMetadataQueryGatheringProgressNotification`,
  `NSMetadataQueryDidFinishGatheringNotification`,
  `NSMetadataQueryDidUpdateNotification`.
- Update delta keys in the DidUpdate userInfo:
  `NSMetadataQueryUpdateAddedItemsKey`,
  `NSMetadataQueryUpdateChangedItemsKey`,
  `NSMetadataQueryUpdateRemovedItemsKey`.
- Search scopes: `NSMetadataQueryLocalComputerScope`,
  `NSMetadataQueryIndexedLocalComputerScope`.
- `NSMetadataItem` with `valueForAttribute:` and the attribute keys
  `NSMetadataItemPathKey`, `NSMetadataItemDisplayNameKey`,
  `NSMetadataItemContentTypeKey`, `NSMetadataItemCFBundleIdentifierKey`.
- `NSMetadataQuery` is not marked main-thread-only in these bindings.
  `setOperationQueue:` directs notification delivery to an
  `NSOperationQueue`, which avoids manual run-loop management on a
  dedicated thread.

## Architectural change: pull to push

Two app discovery traits are pull-based. The platform crate's
(`crates/torchsnap-platform/src/lib.rs`) has `fn applications(&self) ->
PlatformResult<Vec<DiscoveredApp>>`. Core's
`InstalledApps` (`crates/torchsnap-builtin-gadgets/src/ports/installed_apps.rs`) has `fn
discover(&self) -> Result<Vec<DiscoveredApp>, InstalledAppsError>` plus `fn
icon(...) -> Result<Option<SystemIcon>, InstalledAppsError>`, `launch` and
`icon_theme`, which this change leaves alone, and the app
adapter in `crates/torchsnap-app/src/adapters/discovery.rs` maps the first
onto the second and draws icons through the platform's
`Icons::file_icon`. A live query is push-based, so the platform API
has to change shape rather than being worked around, and core's trait and
the adapter follow.

Proposed trait shape (to be discussed), here for core's trait; the platform
trait takes the same events:

```rust
/// Event stream from a discovery backend.
pub enum AppDiscoveryEvent {
    /// Initial gathering finished; the snapshot is complete as far
    /// as the platform index is concerned.
    SnapshotComplete(Vec<DiscoveredApp>),
    /// Incremental change after the initial snapshot.
    Changed {
        added: Vec<DiscoveredApp>,
        changed: Vec<DiscoveredApp>,
        removed: Vec<String>, // DiscoveredApp::id
    },
}

pub trait AppDiscovery: Send + Sync {
    /// Start the backend and deliver events to `listener` for the
    /// lifetime of the discovery object.
    fn start(&self, listener: Box<dyn Fn(AppDiscoveryEvent) + Send + Sync>)
        -> Result<(), AppDiscoveryError>;

    fn icon(&self, app: &DiscoveredApp) -> Result<Option<DynamicImage>, AppDiscoveryError>;
}
```

Alternative considered: keep `discover()` and add an optional watch API,
so the fallback platform stays trivial. This draft rejects it, because two
parallel code paths in the gadget (poll and push) are exactly the
complexity the change should remove. Instead, the fallback implementation
emits one `SnapshotComplete(vec![])` and never calls the listener again.
Open for discussion.

## Implementation plan (proposed)

### 1. Dependencies

None: the `objc2-foundation` features and `block2` are in place (see
above).

### 2. `MetadataQueryDiscovery` (new macOS backend)

New file replacing the mdfind backend in
`crates/torchsnap-platform/src/macos/app_discovery.rs`:

- Build the query on start:
  - `NSPredicate` from
    `kMDItemContentType == 'com.apple.application-bundle'` (the same
    predicate as today's mdfind call).
  - Search scope `NSMetadataQueryLocalComputerScope`. Keep both existing
    Rust-side path filters in `apps_from_bundle_paths`, since scopes
    select volumes, not directories:
    - `is_in_applications_dir` (path contains `/Applications/`). It also
      admits Finder's AirDrop and the other Finder sub-apps through
      `Finder.app/Contents/Applications/`, although Finder itself sits
      outside an Applications folder, so anchoring it to fixed roots
      would drop them.
    - `is_embedded_helper`, which leaves out bundles nested in another
      app unless they sit directly in a folder named `Applications`
      (login items and helpers go, Xcode's Instruments stays).

    Open question: `IndexedLocalComputerScope` instead?
  - Create a dedicated `NSOperationQueue` and `setOperationQueue:` so
    notifications arrive off the main thread without a run loop.
- Register block-based `NSNotificationCenter` observers (via `block2`),
  scoped to the query object, for DidFinishGathering and DidUpdate.
- On **DidFinishGathering**: call `disableUpdates`, snapshot `results()`
  (an array of `NSMetadataItem`), map each item to a `DiscoveredApp`, call
  `enableUpdates`, and emit `SnapshotComplete(apps)`. The disable and
  enable bracket around result enumeration follows the pattern the API
  requires, since updates would otherwise mutate the proxy array during
  iteration.
- On **DidUpdate**: read the three delta arrays from userInfo, map them,
  and emit `Changed { added, changed, removed }`.
- Item mapping: read `NSMetadataItemPathKey` for the path and ID. For
  display name and bundle ID there are two options (open question below):
  metadata attributes (`NSMetadataItemDisplayNameKey`,
  `NSMetadataItemCFBundleIdentifierKey`), or keeping today's `Info.plist`
  parse with its name resolution order (`CFBundleDisplayName`, then
  `CFBundleName`, then filename, `try_discover_app`). Note that
  `NSMetadataItemDisplayNameKey` values may carry the localized, `.app`-less
  display string. Whether it matches the current plist-derived names must
  be verified during implementation before choosing.
- Lifetime: the query object and observers are retained by the discovery
  struct for the app's lifetime, with `stopQuery` and observer removal on
  `Drop`.
- If `startQuery` returns `false`, return an error from `start()` so the
  gadget can log it. Open question: fall back to a one-shot mdfind in that
  case?
- Icons are unchanged: `Icons::file_icon`
  (`crates/torchsnap-platform/src/macos/icons.rs`) through the app adapter.
- An empty snapshot is refused as today: since 0.16.0 `discover_from` in
  `crates/torchsnap-platform/src/macos/app_discovery.rs` returns an error
  for a list without a single app, because the gadget replaces its list
  and deletes its cached icons on success. A `SnapshotComplete` with no
  apps needs the same treatment, or a finished gathering on a cold index
  wipes the launcher.

### 3. Gadget integration (`crates/torchsnap-builtin-gadgets/src/app_launcher.rs`)

- Delete `REFRESH_INTERVAL_SECS`, `RETRY_INTERVAL_SECS`,
  `last_refresh_unix_seconds`, `retry_not_before_unix_seconds`, the
  `discovering` gate and `maybe_trigger_background_refresh`. Polling is gone.
  Decide what the settings page's "Rescan now" button does then.
- `enable()` calls `discovery.start(listener)`. The listener updates
  `cache: Arc<RwLock<Listing>>` (the applications and the catalog built
  from them):
  - `SnapshotComplete`: replace the cache, then run icon extraction and
    `icon_cache.cleanup` (the existing `extract_icons` helper) on the
    complete set.
  - `Changed`: patch the cache (insert or replace by id, remove by id),
    and extract icons only for added or changed entries. **No cleanup on
    deltas.** Cleanup only ever runs against a complete snapshot, so a
    partial index state can never delete valid icons again (the failure
    amplifier observed on 2026-07-15).
- Icon extraction stays off the notification thread. Spawn a worker,
  because `extract_icons` is the slow phase. The two-phase publish in
  today's `enable()` already establishes this pattern.
- `entries()` just reads the cache, as today.

### 4. The other implementations (`linux/entries/apps.rs`, `unsupported/app_discovery.rs` and `fake/app_discovery.rs` in `crates/torchsnap-platform/src/`)

Linux reads the desktop files (`DesktopApps`) and can emit one
`SnapshotComplete` per scan. How it learns of later changes without the
gadget's polling, which this plan deletes, is open.

The unsupported one emits `SnapshotComplete` of whatever the current
`applications()` stub returns (an empty list), and never emit again. The fake
for tests should emit the list it was given and let a test push `Changed` events.

### 5. Out of scope

The settings-discovery path (`crates/torchsnap-builtin-gadgets/src/ports/settings_discovery.rs`
and `crates/torchsnap-platform/src/macos/system_settings.rs`) is a separate trait and keeps its current
mechanism.

## Test coverage (to be part of the implementation)

- **Pure-logic unit tests** (no AppKit objects): extract the path filter,
  snapshot patching (apply added, changed and removed to a Vec) and name
  resolution into plain functions. Cases: empty delta; removal of an id
  not in the cache; add of an id already present (replace, not duplicate);
  paths outside `/Applications/` filtered from snapshots and deltas; an app
  removed and then re-added.
- **Gadget tests with a scripted mock discovery** implementing the new
  trait. Assert that `entries()` reflects `SnapshotComplete` and `Changed`
  sequences. Assert that icon-cache `cleanup` is invoked after a snapshot
  but not after deltas. Assert that a delta arriving before any snapshot
  does not panic.
- **macOS integration test** (`#[cfg(all(test, target_os = "macos"))]`,
  the same gating as the existing tests in
  `crates/torchsnap-platform/src/macos/app_discovery_tests.rs`): construct the real
  query, start it, wait for DidFinishGathering with a timeout, and assert
  at least one result under an Applications directory. Caveat: it depends
  on the host's Spotlight state, like the existing
  `finder_resolves_to_its_bundle` test in
  `crates/torchsnap-platform/src/macos/application_lookup_tests.rs`
  depends on Finder being installed.
- **Manual verification**: quit and relaunch the app right after a reboot.
  The launcher list should converge to the full set without interaction as
  the index warms.

## Documentation updates (to be part of the implementation)

- Rewrite the module header of `crates/torchsnap-platform/src/macos/app_discovery.rs`
  (it currently describes mdfind) and the trait docs in
  `crates/torchsnap-platform/src/lib.rs` and
  `crates/torchsnap-builtin-gadgets/src/ports/installed_apps.rs` (they document the pull
  contract).
- Update the app-launcher module header (`crates/torchsnap-builtin-gadgets/src/app_launcher.rs`,
  which currently documents the 5-minute refresh).
- CHANGELOG entry.
- Decide whether this warrants an ADR. The project records decisions as
  ADRs, e.g. 0018 and 0035.

## Alternatives considered

A first analysis of direct APIs instead of `mdfind` (2026-03-25) found
four options. Only the third is this todo's proposal.

- `_LSCopyAllApplicationURLs`: a private, undocumented LaunchServices
  call, `void _LSCopyAllApplicationURLs(NSArray **outURLs)`. No Rust crate
  wraps it, so it needs `unsafe` FFI (an `unsafe extern "C"` declaration
  against CoreServices that returns a `CFArrayRef` of `CFURLRef`s). Risks
  are App Store rejection and breakage in a future macOS release. It reads
  the cached Launch Services database, so it is fast. On 2026-07-15 a
  Swift probe on macOS 26.5.1 returned 365 registered apps, 177 of them
  under Applications directories, including Ghostty.app, which `mdfind`
  missed while the Spotlight store was corrupt. LaunchServices is kept
  independently of the volume metadata store, so this backend is immune to
  that failure mode.
- `LSCopyApplicationURLsForBundleIdentifier`: public, in the
  `core-services` crate (1.0.0), but it needs the bundle ID up front, so
  it cannot discover apps.
- `NSMetadataQuery`: the framework form of the Spotlight query that
  `mdfind` wraps, available through `objc2`. A one-shot use is async and
  callback-based, which is more than polling needs. The live use is what
  this todo proposes.
- Directory scanning with `std::fs::read_dir` over `/Applications`,
  `~/Applications` and `/System/Applications`: simple, public, no
  framework dependency, but it misses apps installed elsewhere.

The app uses `mdfind` behind the `AppDiscovery` trait, so the backend can
be swapped without touching gadget logic. The trait is also the platform
abstraction point (Linux reads `.desktop` files, Windows would read the
Start Menu).

## Open questions

- Trait shape: a callback listener as sketched, or a channel
  (`Receiver<AppDiscoveryEvent>`)?
- Metadata attributes or `Info.plist` parsing for name and bundle ID (see
  the item-mapping note above)?
- Scope: `NSMetadataQueryLocalComputerScope` or
  `NSMetadataQueryIndexedLocalComputerScope`?
- Fallback if `startQuery` fails: error only, or keep the mdfind one-shot as
  a degraded mode?
- Use `NSMetadataQueryGatheringProgressNotification` to publish partial
  results during the initial gathering (faster first paint, but it
  reintroduces partial-state handling), or wait for DidFinishGathering?
- What replaces the 5-minute polling on Linux: a watch on the application
  directories, or a timer inside `DesktopApps`?
- Interaction with the persistent-cache todo: if a persisted list is
  adopted, it is served until the first `SnapshotComplete` replaces it.

## Relations

- Relates to: [Decide whether the discovered app list persists across restarts](01KXJDZ6QYCN1WDPAWM0RD0W75-decide-whether-the-discovered-app-list-persists-across-restarts.md), a persisted last-known-good list and this query compose.
