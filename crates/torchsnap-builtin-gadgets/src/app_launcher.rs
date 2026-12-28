// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Application Launcher Gadget
//
// Catalog gadget that exposes installed applications as
// searchable entries. Applications are discovered at startup
// via the platform's `InstalledApps` implementation and cached
// in memory. A background refresh runs every 5 minutes to
// pick up newly installed or removed applications without
// blocking the search path. A refresh that fails keeps the cached
// list and the icons. A search within 30 seconds of a failed
// refresh starts no new one, so a failing discovery costs one
// attempt per 30 seconds of searching, not one per keystroke. The
// settings page's "Rescan now" runs a discovery at once, whatever the
// interval and the back-off say. One discovery runs at a time.
//
// Icons are extracted via `InstalledApps::icon` and
// cached on disk as WebP. The `IconCache` handles mtime-based
// invalidation and orphan cleanup.
//
// The host asks for the catalog on every keystroke. The gadget builds
// it once per discovery, with the commands encoded, and hands out the
// shared slice, so a keystroke copies no entry.
//
// Actions:
//   - Open (primary): launch the application through
//     `InstalledApps::launch`
//   - Reveal (secondary): show its path in the file manager
// =========================================================

use std::collections::HashSet;
use std::panic;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, PoisonError, RwLock};
use std::thread;
use std::time::Instant;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Icon;

use anyhow::Context;

use crate::ports::icon::{entry_icon, icon_key};
use crate::ports::installed_apps::{DiscoveredApp, InstalledApps};
use torchsnap_base::time::now_unix_seconds;
use torchsnap_gadget_manifest::permissions::OpenerPermissionsDef;
use torchsnap_gadget_manifest::{GadgetId, ItemId};
use torchsnap_gadget_services::caps::{CapRequest, ProvisionedCaps};
use torchsnap_gadget_services::host_api::commands::types::{
    CatalogEntry, EntryActions, NativeOutcome,
};
use torchsnap_gadget_services::host_api::host::{OPEN_TIMEOUT, OpenLimit};
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_storage::StorageKey;

use torchsnap_gadget_services::host_api::gadget_contract::{ErasedSearch, encode_catalog};

use torchsnap_base::settings::page::{ActionStyle, Item, Section, SettingsPage};
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, SettingsActionReply};

/// How long before the cached app list is considered stale and
/// a background refresh is triggered.
/// The id of the gadget, built once from a literal that follows the id rule.
static ID: LazyLock<GadgetId> = LazyLock::new(|| {
    GadgetId::new("app-torchsnap-launcher").expect("a literal that follows the id rule")
});

const REFRESH_INTERVAL_SECS: i64 = 300; // 5 minutes

/// How long after a failed refresh searches start no new one.
const RETRY_INTERVAL_SECS: i64 = 30;

pub struct AppLauncherGadget {
    caps: Arc<ProvisionedCaps>,
    cache: Arc<RwLock<Listing>>,
    last_refresh_unix_seconds: Arc<AtomicI64>,
    retry_not_before_unix_seconds: Arc<AtomicI64>,
    discovering: Arc<DiscoveryGate>,
    discovery: Arc<dyn InstalledApps>,
}

impl AppLauncherGadget {
    pub fn cap_requests() -> Vec<CapRequest> {
        vec![
            CapRequest::IconCache,
            CapRequest::Opener {
                permissions: OpenerPermissionsDef {
                    schemes: vec!["*".into()],
                    open_path: false,
                    reveal_path: true,
                },
            },
        ]
    }

    pub fn new(caps: Arc<ProvisionedCaps>, discovery: impl InstalledApps + 'static) -> Self {
        Self {
            caps,
            cache: Arc::new(RwLock::new(Listing::default())),
            last_refresh_unix_seconds: Arc::new(AtomicI64::new(0)),
            retry_not_before_unix_seconds: Arc::new(AtomicI64::new(0)),
            discovering: Arc::new(DiscoveryGate::default()),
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
        // A search that finds a discovery running starts none, so
        // keystrokes in quick succession start one refresh thread at most.
        let entry = self.discovering.try_enter()?;

        // The due check runs while this search holds the gate, so it
        // sees the stamps the discovery before it wrote before it gave
        // the gate back.
        let due = refresh_is_due(
            now_unix_seconds(),
            self.last_refresh_unix_seconds.load(Ordering::SeqCst),
            self.retry_not_before_unix_seconds.load(Ordering::SeqCst),
        );
        if !due {
            return None;
        }

        let cache = Arc::clone(&self.cache);
        let timestamp = Arc::clone(&self.last_refresh_unix_seconds);
        let end = RefreshEnd {
            retry_not_before_unix_seconds: Arc::clone(&self.retry_not_before_unix_seconds),
            failed: true,
            _gate: entry,
        };
        let discovery = Arc::clone(&self.discovery);
        let icon_cache = Arc::clone(self.caps.icon_cache());

        Some(thread::spawn(move || {
            // Naming the whole guard moves it into the thread; a
            // closure that only touched `end.failed` would capture
            // that field alone and drop the guard here, at once.
            let mut end = end;
            let refresh =
                || match replace_apps(&*discovery, &icon_cache, &cache, &timestamp, "background") {
                    Ok(_) => end.failed = false,
                    Err(e) => log::warn!("background app discovery failed: {e:#}"),
                };

            // The panic hook's output goes to stderr, which a release
            // build started from Finder discards. Logging the message
            // here puts it in the log, then the panic goes on so the
            // thread still ends as panicked.
            if let Err(payload) = panic::catch_unwind(panic::AssertUnwindSafe(refresh)) {
                log::error!(
                    "background app discovery panicked: {}",
                    torchsnap_base::panics::panic_message(&*payload)
                );
                panic::resume_unwind(payload);
            }
        }))
    }

    /// The settings page's rescan: a discovery now, whatever the
    /// refresh interval or the back-off after a failure say. It replaces
    /// the list and the icons as a background refresh does. The reply
    /// says how many applications it found, or why it failed.
    fn rescan(&self) -> SettingsActionReply {
        // A refresh that runs may have listed the folders before the
        // change the user pressed the button for. The rescan therefore
        // waits for it to end and then discovers on its own, rather
        // than answering with that refresh's list.
        let mut end = RefreshEnd {
            retry_not_before_unix_seconds: Arc::clone(&self.retry_not_before_unix_seconds),
            failed: true,
            _gate: self.discovering.enter(),
        };
        let replaced = replace_apps(
            &*self.discovery,
            self.caps.icon_cache(),
            &self.cache,
            &self.last_refresh_unix_seconds,
            "rescan",
        );
        match replaced {
            Ok(found) => {
                end.failed = false;
                SettingsActionReply {
                    message: None,
                    notice: Some(found_apps(found)),
                }
            }
            Err(e) => {
                log::warn!("app rescan failed: {e:#}");
                SettingsActionReply {
                    message: Some(format!("Could not rescan the applications: {e:#}")),
                    notice: None,
                }
            }
        }
    }
}

/// The applications of a discovery and the catalog built from them,
/// replaced together, so the catalog a search reads lists the apps a
/// reveal looks up.
#[derive(Default)]
struct Listing {
    apps: Vec<DiscoveredApp>,
    /// `apps` as the host matches them, built when the list is replaced.
    catalog: Arc<[CatalogEntry]>,
}

impl Listing {
    fn new(apps: Vec<DiscoveredApp>) -> Self {
        let catalog = encode_catalog(apps.iter().map(catalog_entry).collect());
        Self { apps, catalog }
    }
}

/// The catalog entry of `app`.
fn catalog_entry(app: &DiscoveredApp) -> CatalogEntry<Command> {
    CatalogEntry {
        id: ItemId::new(app.id.clone()),
        title: app.name.clone(),
        subtitle: Some(app.path.to_string_lossy().into_owned()),
        icon: Some(
            app.icon_path
                .as_ref()
                .map(|p| Icon::AssetIcon(p.clone()))
                .unwrap_or_else(|| Icon::HeroIcon("rocket-launch".into())),
        ),
        keywords: app.keywords.clone(),
        actions: app_actions(&app.id),
    }
}

/// One discovery that replaces the cached list and its icons and stamps
/// the time of the success. A failure keeps the cached list rather than
/// clearing it. Returns how many applications the discovery found.
fn replace_apps(
    discovery: &dyn InstalledApps,
    icon_cache: &IconCache,
    cache: &RwLock<Listing>,
    last_refresh_unix_seconds: &AtomicI64,
    kind: &str,
) -> anyhow::Result<usize> {
    let mut apps = discover_logged(discovery, kind)?;
    let valid_keys = extract_icons(icon_cache, discovery, &mut apps);
    icon_cache.cleanup(&ID, &valid_keys);

    let found = apps.len();
    let listing = Listing::new(apps);
    let mut guard = cache.write().expect("app cache not poisoned");
    *guard = listing;
    last_refresh_unix_seconds.store(now_unix_seconds(), Ordering::Relaxed);
    Ok(found)
}

/// What a rescan that found `count` applications reports.
fn found_apps(count: usize) -> String {
    match count {
        0 => "Found no applications".to_owned(),
        1 => "Found 1 application".to_owned(),
        n => format!("Found {n} applications"),
    }
}

/// The id of the settings page's rescan button.
const RESCAN_ACTION: &str = "rescan";

/// The settings page: the rescan button.
fn settings_page() -> SettingsPage {
    SettingsPage {
        sections: vec![Section {
            title: None,
            items: vec![Item::Action {
                label: "Rescan applications".to_owned(),
                description: Some(
                    "Look for new and removed applications, as Torchsnap does on its own \
                     every 5 minutes"
                        .to_owned(),
                ),
                action: RESCAN_ACTION.to_owned(),
                style: ActionStyle::Normal,
                button: Some("Rescan now".to_owned()),
                confirm: None,
                enabled_when: Vec::new(),
            }],
        }],
    }
}

/// Run discovery and log its start, and on success its result count
/// and duration. `kind` names the scan in the records ("initial",
/// "background" or "rescan"). A failure is logged by the caller, which
/// decides how to treat it.
fn discover_logged(
    discovery: &dyn InstalledApps,
    kind: &str,
) -> anyhow::Result<Vec<DiscoveredApp>> {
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

/// What ends a background refresh or a rescan, on every way out of it
/// including a panic. One that did not succeed holds off the next
/// background refresh for `RETRY_INTERVAL_SECS`. The gate is given back
/// after the stamp, since fields drop after `drop` has run, so a search
/// that takes the gate sees the stamp. Without this, a panic would keep
/// the gate and stop all refreshes until the app restarts.
struct RefreshEnd {
    retry_not_before_unix_seconds: Arc<AtomicI64>,
    /// Cleared once the new list is published.
    failed: bool,
    _gate: GateEntry,
}

impl Drop for RefreshEnd {
    fn drop(&mut self) {
        if self.failed {
            self.retry_not_before_unix_seconds
                .store(now_unix_seconds() + RETRY_INTERVAL_SECS, Ordering::SeqCst);
        }
    }
}

/// Whether a discovery runs. One runs at a time: a search that finds
/// one running starts none, and a rescan or the start waits for it to
/// end.
///
/// A poisoned lock is taken as it is: the flag is only ever set or
/// cleared whole, so a panic elsewhere cannot leave it half written,
/// and `GateEntry::drop` must not panic while a panic unwinds.
#[derive(Default)]
struct DiscoveryGate {
    running: Mutex<bool>,
    ended: Condvar,
}

impl DiscoveryGate {
    /// The gate, if no discovery runs.
    fn try_enter(self: &Arc<Self>) -> Option<GateEntry> {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if *running {
            return None;
        }
        *running = true;
        Some(GateEntry(Arc::clone(self)))
    }

    /// The gate, once the discovery that runs, if any, has ended.
    fn enter(self: &Arc<Self>) -> GateEntry {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        while *running {
            running = self
                .ended
                .wait(running)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *running = true;
        GateEntry(Arc::clone(self))
    }
}

/// A discovery's hold on the gate, given back when it drops.
struct GateEntry(Arc<DiscoveryGate>);

impl Drop for GateEntry {
    fn drop(&mut self) {
        *self
            .0
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = false;
        self.0.ended.notify_all();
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
fn refresh_is_due(
    now_unix_seconds: i64,
    last_refresh_unix_seconds: i64,
    retry_not_before_unix_seconds: i64,
) -> bool {
    let retry_wait = retry_not_before_unix_seconds - now_unix_seconds;
    let in_retry_window = (1..=RETRY_INTERVAL_SECS).contains(&retry_wait);

    now_unix_seconds - last_refresh_unix_seconds >= REFRESH_INTERVAL_SECS && !in_retry_window
}

/// Run icon extraction for each discovered app, populating their
/// `icon_path` field and returning the set of valid cache keys
/// for orphan cleanup.
fn extract_icons(
    icon_cache: &IconCache,
    discovery: &dyn InstalledApps,
    apps: &mut [DiscoveredApp],
) -> HashSet<StorageKey> {
    let mut valid_keys = HashSet::with_capacity(apps.len());
    let theme = discovery.icon_theme();

    for app in apps.iter_mut() {
        let key = icon_key(
            &format!(
                "{}:{}",
                app.path.display(),
                app.bundle_id.as_deref().unwrap_or("")
            ),
            theme.as_deref(),
        );

        let source_mtime = torchsnap_gadget_services::images::icons::source_mtime(&app.path);

        if let Some(path) = entry_icon(icon_cache, &ID, &key, source_mtime, || {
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
/// The id the host registers the gadget under.
pub fn gadget_id() -> &'static GadgetId {
    &ID
}

pub fn metadata() -> torchsnap_gadget_services::host_api::gadget_contract::GadgetMetadata {
    torchsnap_gadget_services::host_api::gadget_contract::GadgetMetadata {
        id: "app-torchsnap-launcher",
        label: "App Launcher",
        description: "Search and launch installed applications",
        icon: "heroicons:magnifying-glass",
    }
}

#[cfg(test)]
#[path = "app_launcher_metadata_tests.rs"]
mod metadata_tests;

impl Gadget for AppLauncherGadget {
    fn id(&self) -> &GadgetId {
        &ID
    }

    // `disable()` is the default no-op, so quit does not wait for `enable()`.
    // A gadget that gains a `disable()` must drop this override.
    fn has_disable(&self) -> bool {
        false
    }

    fn enable(&self) -> anyhow::Result<()> {
        let icon_cache = self.caps.icon_cache();

        // The start holds the gate as well, so a rescan pressed while it
        // runs waits for it, and a search starts no discovery beside it.
        // A failed start sets no back-off: the first search retries it.
        let _discovering = self.discovering.enter();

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
                    let listing = Listing::new(apps.clone());
                    let mut guard = self.cache.write().expect("app cache not poisoned");
                    *guard = listing;
                }
                self.last_refresh_unix_seconds
                    .store(now_unix_seconds(), Ordering::Relaxed);

                // Now extract icons (the slow part). Once done,
                // swap the cache with icon-enriched entries.
                let valid_keys = extract_icons(icon_cache, &*self.discovery, &mut apps);
                icon_cache.cleanup(&ID, &valid_keys);

                let listing = Listing::new(apps);
                let mut guard = self.cache.write().expect("app cache not poisoned");
                *guard = listing;
            }
            Err(e) => {
                log::warn!("initial app discovery failed: {e:#}");
            }
        }
        Ok(())
    }

    fn settings_page(&self) -> Option<SettingsPage> {
        Some(settings_page())
    }

    /// Runs on the host's blocking pool, so the discovery it waits for
    /// does not hold up the settings window.
    fn settings_action(
        &self,
        item: &str,
        _stamp: Option<UserStamp>,
    ) -> anyhow::Result<SettingsActionReply> {
        match item {
            RESCAN_ACTION => Ok(self.rescan()),
            other => anyhow::bail!("the app launcher settings page has no action \"{other}\""),
        }
    }
}

/// What an app entry's actions do. Both carry the app's id
/// (`DiscoveredApp::id`).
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

impl AppLauncherGadget {
    /// Shows the path of the cached app `id` in the file manager. On
    /// Linux the id is no path, so only an app of the last discovery can
    /// be revealed.
    fn reveal(&self, id: &str) -> anyhow::Result<()> {
        let path = self
            .cache
            .read()
            .expect("app cache not poisoned")
            .apps
            .iter()
            .find(|app| app.id == id)
            .map(|app| app.path.to_string_lossy().into_owned())
            .with_context(|| format!("the app {id} is not listed"))?;
        self.caps
            .opener()
            .reveal_path(&path, &OpenLimit::within(OPEN_TIMEOUT))?;
        Ok(())
    }
}

impl ErasedSearch for AppLauncherGadget {
    fn entries(&self) -> Arc<[CatalogEntry]> {
        let _ = self.maybe_trigger_background_refresh();

        let cache = self.cache.read().expect("app cache not poisoned");
        Arc::clone(&cache.catalog)
    }

    /// Runs the command of an entry's action, as `Listing::new` encoded it.
    fn execute(&self, command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        let command = serde_json::from_str::<Command>(command).context("command decode")?;
        match command {
            Command::Open(id) => {
                self.discovery
                    .launch(&id, &OpenLimit::within(OPEN_TIMEOUT))
                    .context("open application")?;
            }
            Command::Reveal(id) => {
                self.reveal(&id)
                    .context("reveal application in file manager")?;
            }
        }

        Ok(NativeOutcome::dismiss())
    }
}

#[cfg(test)]
#[path = "app_launcher_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "app_launcher_log_tests.rs"]
mod log_tests;
