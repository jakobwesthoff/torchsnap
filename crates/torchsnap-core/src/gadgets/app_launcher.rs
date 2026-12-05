// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Application Launcher Gadget
//
// Catalog gadget that exposes installed applications as
// searchable entries. Applications are discovered at startup
// via the platform's `AppDiscovery` implementation and cached
// in memory. A background refresh runs every 5 minutes to
// pick up newly installed or removed applications without
// blocking the search path. A refresh that fails keeps the cached
// list and the icons. A search within 30 seconds of a failed
// refresh starts no new one, so a failing discovery costs one
// attempt per 30 seconds of searching, not one per keystroke.
//
// Icons are extracted via `AppDiscovery::icon` and
// cached on disk as WebP. The `IconCache` handles mtime-based
// invalidation and orphan cleanup.
//
// Actions:
//   - Open (primary): launch the application
//   - Reveal (secondary): show in file manager
// =========================================================

use std::collections::HashSet;
use std::panic;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;

use crate::caps::{CapRequest, OpenerPermissions, ProvisionedCaps};
use crate::commands::types::{CatalogEntry, EntryActions, EntryIcon, NativeOutcome};
use crate::host::{OPEN_WAIT, OpenLimit};
use crate::icons::IconCache;
use crate::platform::app_discovery::{AppDiscovery, DiscoveredApp};
use crate::storage::StorageKey;

use crate::gadget_contract::Search;

use crate::gadget_contract::Gadget;

/// How long before the cached app list is considered stale and
/// a background refresh is triggered.
const REFRESH_INTERVAL_SECS: i64 = 300; // 5 minutes

/// How long after a failed refresh searches start no new one.
const RETRY_INTERVAL_SECS: i64 = 30;

pub struct AppLauncherGadget {
    caps: Arc<ProvisionedCaps>,
    cache: Arc<RwLock<Vec<DiscoveredApp>>>,
    last_refresh: Arc<AtomicI64>,
    retry_not_before: Arc<AtomicI64>,
    refreshing: Arc<AtomicBool>,
    discovery: Arc<dyn AppDiscovery>,
}

impl AppLauncherGadget {
    pub fn cap_requests() -> Vec<CapRequest> {
        vec![
            CapRequest::IconCache,
            CapRequest::Opener {
                permissions: OpenerPermissions {
                    schemes: vec!["*".into()],
                    open_path: true,
                    reveal_path: true,
                },
            },
        ]
    }

    pub fn new(caps: Arc<ProvisionedCaps>, discovery: impl AppDiscovery + 'static) -> Self {
        Self {
            caps,
            cache: Arc::new(RwLock::new(Vec::new())),
            last_refresh: Arc::new(AtomicI64::new(0)),
            retry_not_before: Arc::new(AtomicI64::new(0)),
            refreshing: Arc::new(AtomicBool::new(false)),
            discovery: Arc::new(discovery),
        }
    }

    /// If `refresh_is_due`, spawn a background thread to re-discover
    /// applications. The current `entries()` call returns the existing
    /// (stale) cache immediately; the refresh result is available on
    /// subsequent calls. A failed refresh keeps the cache and sets the
    /// stamp that holds off the next attempt for `RETRY_INTERVAL_SECS`.
    ///
    /// Returns the thread's handle when one was spawned. `entries()`
    /// lets it go; tests join it.
    fn maybe_trigger_background_refresh(&self) -> Option<thread::JoinHandle<()>> {
        // Atomic compare-and-swap prevents multiple concurrent
        // refresh threads if entries() is called rapidly.
        if self
            .refreshing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return None;
        }

        // The due check runs while this search holds the flag, so it
        // sees the stamp a finishing refresh thread wrote before it
        // cleared the flag.
        let due = refresh_is_due(
            unix_now(),
            self.last_refresh.load(Ordering::SeqCst),
            self.retry_not_before.load(Ordering::SeqCst),
        );
        if !due {
            self.refreshing.store(false, Ordering::SeqCst);
            return None;
        }

        let cache = Arc::clone(&self.cache);
        let timestamp = Arc::clone(&self.last_refresh);
        let end = RefreshEnd {
            retry_not_before: Arc::clone(&self.retry_not_before),
            refreshing: Arc::clone(&self.refreshing),
            failed: true,
        };
        let discovery = Arc::clone(&self.discovery);
        let icon_cache = Arc::clone(self.caps.icon_cache());

        Some(thread::spawn(move || {
            // Naming the whole guard moves it into the thread; a
            // closure that only touched `end.failed` would capture
            // that field alone and drop the guard here, at once.
            let mut end = end;
            let refresh = || match discover_logged(&*discovery, "background") {
                Ok(mut apps) => {
                    let valid_keys = extract_icons(&icon_cache, &*discovery, &mut apps);
                    icon_cache.cleanup("app-launcher", &valid_keys);

                    let mut guard = cache.write().expect("app cache not poisoned");
                    *guard = apps;
                    timestamp.store(unix_now(), Ordering::Relaxed);
                    end.failed = false;
                }
                Err(e) => {
                    // Keep serving the old cache rather than clearing it.
                    log::warn!("background app discovery failed: {e:#}");
                }
            };

            // The panic hook's output goes to stderr, which a release
            // build started from Finder discards. Logging the message
            // here puts it in the log, then the panic goes on so the
            // thread still ends as panicked.
            if let Err(payload) = panic::catch_unwind(panic::AssertUnwindSafe(refresh)) {
                log::error!(
                    "background app discovery panicked: {}",
                    panic_message(&*payload)
                );
                panic::resume_unwind(payload);
            }
        }))
    }
}

/// Run discovery and log its start, and on success its result count
/// and duration. `kind` names the scan in the records ("initial" or
/// "background"). A failure is logged by the caller, which decides
/// how to treat it.
fn discover_logged(discovery: &dyn AppDiscovery, kind: &str) -> anyhow::Result<Vec<DiscoveredApp>> {
    log::info!("{kind} app discovery started");
    let started = Instant::now();
    let apps = discovery
        .discover()
        .context("run the application discovery")?;
    log::info!(
        "{kind} app discovery finished: {} apps in {} ms",
        apps.len(),
        started.elapsed().as_millis()
    );
    Ok(apps)
}

/// The text of a panic payload. `panic!` with a literal yields a
/// `&str`, with format arguments a `String`; anything else has no
/// text to show.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("non-text panic payload")
}

/// What ends a refresh thread, on every way out of it including a
/// panic. A refresh that did not succeed holds off the next one for
/// `RETRY_INTERVAL_SECS`, and the refresh flag is cleared after the
/// stamp so a search that takes the flag sees the stamp. Without
/// this, a panic would leave the flag set and stop all refreshes
/// until the app restarts.
struct RefreshEnd {
    retry_not_before: Arc<AtomicI64>,
    refreshing: Arc<AtomicBool>,
    /// Cleared by the thread once the new list is published.
    failed: bool,
}

impl Drop for RefreshEnd {
    fn drop(&mut self) {
        if self.failed {
            self.retry_not_before
                .store(unix_now() + RETRY_INTERVAL_SECS, Ordering::SeqCst);
        }
        self.refreshing.store(false, Ordering::SeqCst);
    }
}

/// Whether a search may start a background refresh now.
///
/// A refresh is due `REFRESH_INTERVAL_SECS` after the last success,
/// unless a failed refresh set a retry stamp that still lies ahead.
/// The stamp only counts when it lies at most `RETRY_INTERVAL_SECS`
/// ahead: a stamp further out means the clock was set back since it
/// was written, and it must not hold a retry for longer than a
/// failure ever does.
fn refresh_is_due(now: i64, last_refresh: i64, retry_not_before: i64) -> bool {
    let retry_wait = retry_not_before - now;
    let in_retry_window = (1..=RETRY_INTERVAL_SECS).contains(&retry_wait);

    now - last_refresh >= REFRESH_INTERVAL_SECS && !in_retry_window
}

/// Run icon extraction for each discovered app, populating their
/// `icon_path` field and returning the set of valid cache keys
/// for orphan cleanup.
fn extract_icons(
    icon_cache: &IconCache,
    discovery: &dyn AppDiscovery,
    apps: &mut [DiscoveredApp],
) -> HashSet<StorageKey> {
    let mut valid_keys = HashSet::with_capacity(apps.len());

    for app in apps.iter_mut() {
        let key = StorageKey::new(&format!(
            "{}:{}",
            app.path.display(),
            app.bundle_id.as_deref().unwrap_or("")
        ));

        let source_mtime = crate::icons::source_mtime(&app.path);

        if let Some(path) = icon_cache.ensure_icon("app-launcher", &key, source_mtime, || {
            discovery
                .icon(app)
                .context("draw the icon of an application")
        }) {
            app.icon_path = Some(path);
        }
        valid_keys.insert(key);
    }

    valid_keys
}

/// How Settings presents this gadget.
pub fn metadata() -> crate::gadget_contract::GadgetMetadata {
    crate::gadget_contract::GadgetMetadata {
        id: "app-launcher",
        label: "App Launcher",
        description: "Search and launch installed applications",
        icon: "heroicons:magnifying-glass",
    }
}

#[cfg(test)]
#[path = "app_launcher_metadata_tests.rs"]
mod metadata_tests;

impl Gadget for AppLauncherGadget {
    fn id(&self) -> &str {
        "app-launcher"
    }

    // `disable()` is the default no-op, so quit does not wait for `enable()`.
    // A gadget that gains a `disable()` must drop this override.
    fn has_disable(&self) -> bool {
        false
    }

    fn enable(&self) -> anyhow::Result<()> {
        let icon_cache = self.caps.icon_cache();

        // Called on a dedicated background thread by the host.
        //
        // Phase 1: Discover apps and publish immediately so search
        // results appear without waiting for icon extraction.
        // Phase 2: Extract icons in the background and update the
        // cache — icons fill in on subsequent searches.
        match discover_logged(&*self.discovery, "initial") {
            Ok(mut apps) => {
                // Publish the app list right away with fallback icons.
                {
                    let mut guard = self.cache.write().expect("app cache not poisoned");
                    *guard = apps.clone();
                }
                self.last_refresh.store(unix_now(), Ordering::Relaxed);

                // Now extract icons (the slow part). Once done,
                // swap the cache with icon-enriched entries.
                let valid_keys = extract_icons(icon_cache, &*self.discovery, &mut apps);
                icon_cache.cleanup("app-launcher", &valid_keys);

                let mut guard = self.cache.write().expect("app cache not poisoned");
                *guard = apps;
            }
            Err(e) => {
                log::warn!("initial app discovery failed: {e:#}");
            }
        }
        Ok(())
    }
}

/// What an app entry's actions do. Both carry the app's id, the
/// path the opener works on (on macOS the `.app` bundle).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Command {
    Open(String),
    Reveal(String),
}

/// Enter opens the app; Cmd+Enter reveals it in the file manager.
fn app_actions(id: &str) -> EntryActions<Command> {
    EntryActions::new()
        .primary("Open", Command::Open(id.to_string()))
        .secondary("Reveal in Finder", Command::Reveal(id.to_string()))
}

impl Search for AppLauncherGadget {
    type Command = Command;

    fn entries(&self) -> Vec<CatalogEntry<Command>> {
        let _ = self.maybe_trigger_background_refresh();

        let cache = self.cache.read().expect("app cache not poisoned");

        cache
            .iter()
            .map(|app| CatalogEntry {
                id: app.id.clone(),
                title: app.name.clone(),
                subtitle: Some(app.path.to_string_lossy().into_owned()),
                icon: Some(
                    app.icon_path
                        .as_ref()
                        .map(|p| EntryIcon::AssetIcon(p.clone()))
                        .unwrap_or_else(|| EntryIcon::HeroIcon("rocket-launch".into())),
                ),
                keywords: vec![],
                actions: app_actions(&app.id),
            })
            .collect()
    }

    fn execute(&self, command: Command) -> anyhow::Result<NativeOutcome> {
        let opener = self.caps.opener();

        match command {
            Command::Open(id) => {
                opener
                    .open_path(&id, &OpenLimit::within(OPEN_WAIT))
                    .context("open application")?;
            }
            Command::Reveal(id) => {
                opener
                    .reveal_path(&id, &OpenLimit::within(OPEN_WAIT))
                    .context("reveal application in file manager")?;
            }
        }

        Ok(NativeOutcome::dismiss())
    }
}

/// Current unix timestamp in seconds.
///
/// Returns 0 on clock skew (system clock before the Unix epoch), which
/// causes the affected entries to sort as if last-used in 1970 rather
/// than panicking.
fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs() as i64
}

#[cfg(test)]
#[path = "app_launcher_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "app_launcher_log_tests.rs"]
mod log_tests;
