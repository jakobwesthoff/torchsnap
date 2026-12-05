// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard Manager Gadget
//
// Catalog gadget that monitors the system clipboard, stores
// history across all content formats, and lets users browse
// and paste previous entries in a launcher view.
//
// Module layout:
//   formats  - format-agnostic extraction and conversion logic
//   preview  - bounded previews of stored images, on the image pool
//   schema   - database migrations, serialized types, constants
//   storage  - SharedState (SQL + file storage)
//   view     - the history view with its detail pane
//   watcher  - clipboard change handler (background thread)
//
// Lifecycle:
//   The host manages enable/disable. On enable(), the gadget
//   opens its database, starts the clipboard watcher and the
//   retention cleanup thread. When the system clipboard cannot
//   be acquired, enable() fails. On disable(), both are stopped.
//   The host calls setting_changed() for runtime updates to
//   retentionDays and bringToFrontOnPaste.
// =========================================================

mod formats;
mod preview;
mod schema;
mod search;
mod settings_page;
mod storage;
mod view;
mod watcher;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use clipboard_rs::{ClipboardContext, ClipboardWatcher, ClipboardWatcherContext, WatcherShutdown};
use torchsnap_gadget_ui::View;

use crate::caps::{CapRequest, ProvisionedCaps};
use crate::commands::types::{CatalogEntry, EntryActions, EntryIcon, NativeOutcome};
use crate::platform::clipboard::ClipboardPlatform;
use crate::settings::SettingsInit;
use crate::views::{ErasedUi, ViewHost};

use self::schema::PLUGIN_ID;
use self::storage::SharedState;
use self::view::{ClipboardViews, HistoryMsg, HistoryView, PreviewBook, StateCell};
use self::watcher::WatcherHandler;

use super::{Gadget, Search, SettingsActionReply, StatLine};

/// How often the retention cleanup thread wakes to delete expired
/// entries. Chosen to be infrequent enough to be negligible, but
/// frequent enough that disk usage doesn't grow unbounded.
const RETENTION_CLEANUP_INTERVAL: Duration = Duration::from_secs(30 * 60);

// =========================================================
// WatcherLifecycle — shared mutable watcher state
//
// Extracted into its own struct behind Arc<Mutex<...>> so that
// both the lifecycle management thread and disable() can
// start/stop the watcher independently.
// =========================================================

pub(super) struct WatcherLifecycle {
    /// Shutdown handle for clipboard-rs. Present while running.
    watcher_shutdown: Option<WatcherShutdown>,

    /// Whether the watcher is currently running.
    pub running: bool,

    /// Flipped to true during app teardown. The lifecycle thread
    /// checks this to know when to exit entirely (vs. just
    /// stopping the watcher because `enabled` was toggled off).
    pub app_shutting_down: bool,
}

// =========================================================
// ClipboardGadget
// =========================================================

pub struct ClipboardGadget {
    caps: Arc<ProvisionedCaps>,
    platform: Arc<dyn ClipboardPlatform>,

    /// Shared state (DB + file storage). Initialized in `enable()`,
    /// cleared in `disable()`. The history view reads the same cell.
    state: StateCell,

    /// The history view's host. The host reads `ui()` once, before the
    /// first `enable()`, so it is built with the gadget.
    views: Arc<ViewHost<HistoryView>>,

    /// The ready previews the views keep, which go with the entries.
    previews: Arc<PreviewBook>,

    /// Shared lifecycle state for the watcher, accessible from
    /// both the enable/disable path and background threads.
    lifecycle: Arc<Mutex<WatcherLifecycle>>,

    /// Condvar paired with `lifecycle` mutex. Signaled when the
    /// retention thread should wake (either for cleanup or
    /// shutdown).
    retention_condvar: Arc<Condvar>,

    /// Current retention days value. Updated by the host via
    /// `setting_changed("retentionDays", ...)`. Read by the
    /// retention cleanup thread each cycle.
    retention_days: Arc<AtomicU32>,

    /// Whether to bump pasted entries to the top of history.
    /// Updated by the host via `setting_changed("bringToFrontOnPaste", ...)`.
    bring_to_front: Arc<AtomicBool>,

    /// Acquires the system clipboard for the watcher. Always
    /// [`open_system_clipboard`] outside tests, which replace it to
    /// make the acquisition fail.
    open_clipboard: fn() -> Result<ClipboardAccess>,
}

/// What the clipboard watcher needs from the system.
struct ClipboardAccess {
    watcher: ClipboardWatcherContext<WatcherHandler>,
    clipboard: ClipboardContext,
}

/// Acquire the system clipboard. On macOS this cannot fail; on Linux
/// it fails without a reachable X server.
fn open_system_clipboard() -> Result<ClipboardAccess> {
    let watcher = ClipboardWatcherContext::new()
        .map_err(anyhow::Error::from_boxed)
        .context("create the clipboard watcher")?;
    let clipboard = ClipboardContext::new()
        .map_err(anyhow::Error::from_boxed)
        .context("acquire the clipboard context")?;
    Ok(ClipboardAccess { watcher, clipboard })
}

impl ClipboardGadget {
    pub fn cap_requests() -> Vec<CapRequest> {
        vec![CapRequest::Settings, CapRequest::PathResolver]
    }

    pub fn new(caps: Arc<ProvisionedCaps>, platform: impl ClipboardPlatform + 'static) -> Self {
        Self::with_writer(caps, Arc::new(platform), view::system_writer())
    }

    /// The gadget with the history's pastes going to `write` instead of the
    /// system clipboard.
    fn with_writer(
        caps: Arc<ProvisionedCaps>,
        platform: Arc<dyn ClipboardPlatform>,
        write: view::Writer,
    ) -> Self {
        let state: StateCell = Arc::default();
        let bring_to_front = Arc::new(AtomicBool::new(true));
        let previews = Arc::new(PreviewBook::default());
        let views = ClipboardViews::host(
            Arc::clone(&state),
            Arc::clone(&bring_to_front),
            Arc::clone(&platform),
            write,
            preview::Previews::system(),
            Arc::clone(&previews),
        );
        Self {
            caps,
            platform,
            state,
            views,
            previews,
            lifecycle: Arc::new(Mutex::new(WatcherLifecycle {
                watcher_shutdown: None,
                running: false,
                app_shutting_down: false,
            })),
            retention_condvar: Arc::new(Condvar::new()),
            retention_days: Arc::new(AtomicU32::new(30)),
            bring_to_front,
            open_clipboard: open_system_clipboard,
        }
    }

    /// The state `enable()` opened. A settings page request can arrive
    /// before `enable()` finishes or after `disable()`, so its absence is
    /// an error for the caller, not a bug.
    fn state(&self) -> Result<Arc<SharedState>> {
        self.state
            .lock()
            .expect("state not poisoned")
            .clone()
            .context("clipboard gadget is not enabled")
    }
}

/// The stored `retentionDays` setting as a day count. The settings
/// slider offers 1 to 365, but the store accepts any number: below one
/// day counts as one day, and values beyond `u32` saturate instead of
/// wrapping around to zero.
fn retention_days_from(days: u64) -> u32 {
    u32::try_from(days).unwrap_or(u32::MAX).max(1)
}

/// Start the clipboard watcher and retention cleanup thread on the
/// acquired clipboard.
///
/// Standalone function (not a method) so it can be called from
/// `enable()` without borrowing issues.
fn start_watcher(
    access: ClipboardAccess,
    platform: &Arc<dyn ClipboardPlatform>,
    state: &Arc<SharedState>,
    views: &Arc<ViewHost<HistoryView>>,
    lifecycle: &Arc<Mutex<WatcherLifecycle>>,
    retention_condvar: &Arc<Condvar>,
    retention_days: &Arc<AtomicU32>,
) {
    let mut lc = lifecycle.lock().expect("lifecycle not poisoned");
    if lc.running {
        return;
    }

    // ----- Clipboard watcher thread -----
    let ClipboardAccess {
        watcher: mut watcher_ctx,
        clipboard,
    } = access;

    let handler = WatcherHandler {
        platform: Arc::clone(platform),
        state: Arc::clone(state),
        views: Arc::clone(views),
        shutdown: Arc::clone(lifecycle),
        clipboard,
    };

    watcher_ctx.add_handler(handler);
    lc.watcher_shutdown = Some(watcher_ctx.get_shutdown_channel());
    lc.running = true;

    // Drop the lock before spawning threads.
    drop(lc);

    thread::spawn(move || {
        watcher_ctx.start_watch();
    });

    // ----- Retention cleanup thread -----
    let retention_state = Arc::clone(state);
    let retention_lifecycle = Arc::clone(lifecycle);
    let retention_cv = Arc::clone(retention_condvar);
    let retention_days = Arc::clone(retention_days);

    thread::spawn(move || {
        retention_cleanup_loop(
            retention_state,
            retention_lifecycle,
            retention_cv,
            retention_days,
        );
    });
}

/// Stop the clipboard watcher and signal the retention thread
/// to exit.
fn stop_watcher(lifecycle: &Arc<Mutex<WatcherLifecycle>>, retention_condvar: &Arc<Condvar>) {
    let mut lc = lifecycle.lock().expect("lifecycle not poisoned");
    if !lc.running {
        return;
    }

    lc.running = false;

    if let Some(shutdown) = lc.watcher_shutdown.take() {
        shutdown.stop();
    }

    // Wake the retention thread so it sees the flag and exits.
    retention_condvar.notify_all();
}

/// Retention cleanup loop. Runs on a dedicated thread, sleeping
/// for `RETENTION_CLEANUP_INTERVAL` between cycles. Reads the
/// current `retentionDays` from the shared atomic each cycle.
/// Exits when the lifecycle transitions to not-running or app
/// shutdown.
fn retention_cleanup_loop(
    state: Arc<SharedState>,
    lifecycle: Arc<Mutex<WatcherLifecycle>>,
    condvar: Arc<Condvar>,
    retention_days: Arc<AtomicU32>,
) {
    loop {
        let days = retention_days.load(Ordering::Relaxed);

        if let Err(e) = state.delete_expired_entries(days) {
            log::warn!("clipboard: retention cleanup failed: {e:#}");
        }

        // Sleep until either the interval elapses or we're
        // signaled to wake (shutdown/disable).
        let lc = lifecycle.lock().expect("lifecycle not poisoned");
        let result = condvar
            .wait_timeout(lc, RETENTION_CLEANUP_INTERVAL)
            .expect("lifecycle not poisoned");

        // Check if we should exit: either no longer running
        // (disabled) or app is shutting down.
        let lc = result.0;
        if !lc.running || lc.app_shutting_down {
            break;
        }
    }
}

// =========================================================
// Gadget Implementation
// =========================================================

/// How Settings presents this gadget.
pub fn metadata() -> super::GadgetMetadata {
    super::GadgetMetadata {
        id: PLUGIN_ID,
        label: "Clipboard",
        description: "Clipboard history with search and paste",
        icon: "heroicons:clipboard-document-list",
    }
}

#[cfg(test)]
mod metadata_tests {
    use super::PLUGIN_ID;
    use super::metadata;
    use crate::gadgets::GadgetMetadata;

    #[test]
    fn strings_are_the_ones_settings_lists() {
        assert_eq!(
            metadata(),
            GadgetMetadata {
                id: "clipboard-manager",
                label: "Clipboard",
                description: "Clipboard history with search and paste",
                icon: "heroicons:clipboard-document-list",
            }
        );
    }

    #[test]
    fn metadata_id_is_the_gadget_id() {
        assert_eq!(metadata().id, PLUGIN_ID);
    }
}

impl Gadget for ClipboardGadget {
    fn id(&self) -> &str {
        PLUGIN_ID
    }

    fn initialize_settings(&self, settings: SettingsInit) -> SettingsInit {
        settings
            .ensure("retentionDays", 30)
            .ensure("bringToFrontOnPaste", true)
            .ensure("shortcut.open-clipboard", "CmdOrCtrl+Shift+V")
    }

    fn shortcuts(&self) -> Vec<super::GadgetShortcut> {
        vec![super::GadgetShortcut {
            id: "open-clipboard".into(),
            label: "Open Clipboard History".into(),
            default_shortcut: "CmdOrCtrl+Shift+V".into(),
            settings_key: "shortcut.open-clipboard".into(),
        }]
    }

    fn settings_page(&self) -> Option<crate::settings::page::SettingsPage> {
        Some(settings_page::page())
    }

    fn handle_shortcut(&self, _shortcut_id: &str) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::open_view(HistoryView::NAME))
    }

    fn ui(&self) -> Option<Arc<dyn ErasedUi>> {
        Some(Arc::clone(&self.views) as Arc<dyn ErasedUi>)
    }

    fn enable(&self) -> anyhow::Result<()> {
        // Resolve the gadget data directory from the path resolver cap.
        let data_dir = self
            .caps
            .path_resolver()
            .resolve("gadget-data")
            .expect("gadget-data is a recognized path variable")
            .to_path_buf();

        let shared = Arc::new(SharedState::open(&data_dir)?);

        // Without the clipboard the gadget records nothing and its
        // retention cleanup never runs, so it fails to start. Acquiring
        // the clipboard before the state is kept means a failure leaves
        // nothing behind.
        let access = (self.open_clipboard)().context("start the clipboard watcher")?;

        *self.state.lock().expect("state not poisoned") = Some(Arc::clone(&shared));

        // Read initial values for settings managed via setting_changed.
        let settings = self.caps.settings();
        let retention = settings
            .get::<u64>("retentionDays")
            .map_or(30, retention_days_from);
        self.retention_days.store(retention, Ordering::Relaxed);

        let bring_to_front: bool = settings.get("bringToFrontOnPaste").unwrap_or(true);
        self.bring_to_front.store(bring_to_front, Ordering::Relaxed);

        // Reset the shutdown flag in case this is a re-enable.
        {
            let mut lc = self.lifecycle.lock().expect("lifecycle not poisoned");
            lc.app_shutting_down = false;
        }

        // ----- Start watcher + retention thread -----
        start_watcher(
            access,
            &self.platform,
            &shared,
            &self.views,
            &self.lifecycle,
            &self.retention_condvar,
            &self.retention_days,
        );
        Ok(())
    }

    fn disable(&self) {
        // Signal shutdown and stop the watcher + retention thread.
        {
            let mut lc = self.lifecycle.lock().expect("lifecycle not poisoned");
            lc.app_shutting_down = true;
        }
        stop_watcher(&self.lifecycle, &self.retention_condvar);

        // Drop the host's reference to the database and file storage.
        // Operations already running hold their own `Arc` and finish;
        // the database closes when the last one does.
        self.state.lock().expect("state not poisoned").take();
        self.previews.forget_all();
    }

    fn setting_changed(&self, key: &str, value: serde_json::Value) {
        match key {
            "retentionDays" => {
                if let Some(days) = value.as_u64() {
                    self.retention_days
                        .store(retention_days_from(days), Ordering::Relaxed);
                    // Wake the retention thread so it picks up the new value.
                    self.retention_condvar.notify_all();
                }
            }
            "bringToFrontOnPaste" => {
                if let Some(v) = value.as_bool() {
                    self.bring_to_front.store(v, Ordering::Relaxed);
                }
            }
            _ => {}
        }
    }

    /// The statistics block of the settings page.
    fn stats(&self, item: &str) -> Result<Vec<StatLine>> {
        match item {
            "settings_stats" => Ok(settings_page::stats_rows(&self.state()?.stats()?)),
            other => anyhow::bail!("the clipboard settings page has no statistics \"{other}\""),
        }
    }

    /// Clearing the history from the settings page, which reloads every
    /// open history.
    fn settings_action(&self, item: &str) -> Result<SettingsActionReply> {
        match item {
            "settings_clear_history" => {
                self.state()?.clear_all()?;
                self.previews.forget_all();
                self.views.notify_all(&HistoryMsg::HistoryChanged);
                Ok(SettingsActionReply::default())
            }
            other => anyhow::bail!("the clipboard settings page has no action \"{other}\""),
        }
    }
}

/// What the clipboard gadget's catalog entry does.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Command {
    /// Switch the launcher to the clipboard history view.
    ShowHistory,
}

impl Search for ClipboardGadget {
    type Command = Command;

    fn entries(&self) -> Vec<CatalogEntry<Command>> {
        vec![CatalogEntry {
            id: "clipboard-history".into(),
            title: "Clipboard History".into(),
            subtitle: Some("Browse and paste from clipboard history".into()),
            icon: Some(EntryIcon::HeroIcon("clipboard-document-list".into())),
            keywords: vec![
                "clipboard".into(),
                "paste".into(),
                "history".into(),
                "copy".into(),
            ],
            actions: EntryActions::new().primary("Open", Command::ShowHistory),
        }]
    }

    fn execute(&self, command: Command) -> Result<NativeOutcome> {
        match command {
            Command::ShowHistory => Ok(NativeOutcome::open_view(HistoryView::NAME)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::caps::PathResolverCap;
    use crate::paths::{GadgetPaths, PlatformPaths};

    struct QuietClipboard;

    impl ClipboardPlatform for QuietClipboard {
        fn is_sensitive(&self) -> bool {
            false
        }

        fn is_self_written(&self) -> bool {
            false
        }

        fn ownership_marker(&self) -> Option<clipboard_rs::ClipboardContent> {
            None
        }
    }

    /// Caps with only the path resolver, so `gadget-data` points at
    /// `data_dir`. The settings cap needs a settings store and is left
    /// out, which limits these tests to paths that fail or finish
    /// before reading settings.
    fn gadget_with_data_dir(data_dir: &std::path::Path) -> ClipboardGadget {
        let paths = GadgetPaths {
            platform: Arc::new(PlatformPaths {
                home: data_dir.join("home"),
                xdg_config: data_dir.join("config"),
                xdg_data: data_dir.join("data"),
            }),
            gadget_data: data_dir.to_path_buf(),
            gadget_archive: data_dir.join("archive"),
        };
        let caps = ProvisionedCaps {
            opener: None,
            http: None,
            filesystem: None,
            command: None,
            clipboard: None,
            sql_storage: None,
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: Some(Arc::new(PathResolverCap::new(Arc::new(paths)))),
        };
        ClipboardGadget::new(Arc::new(caps), QuietClipboard)
    }

    fn opened_state(data_dir: &std::path::Path) -> Arc<SharedState> {
        Arc::new(SharedState::open(data_dir).expect("a fresh temp dir holds a database"))
    }

    /// The gadget with `state` as if `enable()` had opened it, and the
    /// notifies of its views recorded.
    fn enabled(
        data_dir: &std::path::Path,
    ) -> (ClipboardGadget, Arc<std::sync::Mutex<Vec<String>>>) {
        let gadget = gadget_with_data_dir(data_dir);
        *gadget.state.lock().expect("state not poisoned") = Some(opened_state(data_dir));
        let notified: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let into = Arc::clone(&notified);
        gadget.views.bind(Arc::new(move |_session, text| {
            into.lock().expect("not poisoned").push(text.to_owned());
        }));
        (gadget, notified)
    }

    #[test]
    fn catalog_entry_opens_the_history_view() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gadget = gadget_with_data_dir(dir.path());

        let entries = Search::entries(&gadget);
        assert_eq!(entries.len(), 1);
        let primary = entries[0].actions.primary.as_ref().expect("primary action");
        assert_eq!(primary.command, Command::ShowHistory);

        let outcome = Search::execute(&gadget, Command::ShowHistory).expect("runs");
        assert_eq!(outcome, NativeOutcome::open_view("history"));
    }

    #[test]
    fn the_shortcut_opens_the_history_view() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gadget = gadget_with_data_dir(dir.path());

        let outcome = Gadget::handle_shortcut(&gadget, "open-clipboard").expect("runs");

        assert_eq!(outcome, NativeOutcome::open_view("history"));
    }

    #[test]
    fn the_gadget_runs_the_history_view_before_it_is_enabled() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gadget = gadget_with_data_dir(dir.path());

        let ui = gadget.ui().expect("the clipboard has views");

        assert_eq!(
            ui.describe(),
            [torchsnap_gadget_ui::ViewInfo::new("history", None, false)]
        );
    }

    #[test]
    fn enable_reports_a_database_that_cannot_be_opened() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("sql"),
            b"a file where the directory belongs",
        )
        .expect("write blocker file");

        let error = gadget_with_data_dir(dir.path())
            .enable()
            .expect_err("enable fails without a database");

        assert!(format!("{error:#}").contains("open clipboard database"));
    }

    /// Only acquires the handles; nothing reads or writes the
    /// pasteboard, and no watcher starts.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_clipboard_is_acquired_on_macos() {
        assert!(open_system_clipboard().is_ok());
    }

    #[test]
    fn enable_fails_when_the_clipboard_cannot_be_acquired() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut gadget = gadget_with_data_dir(dir.path());
        gadget.open_clipboard = || anyhow::bail!("no pasteboard");

        let error = gadget
            .enable()
            .expect_err("enable fails without a clipboard");

        let chain = format!("{error:#}");
        assert!(chain.contains("start the clipboard watcher"), "{chain}");
        assert!(chain.contains("no pasteboard"), "{chain}");
        let not_enabled = gadget
            .stats("settings_stats")
            .expect_err("a failed enable keeps no state");
        assert!(format!("{not_enabled:#}").contains("not enabled"));
    }

    #[test]
    fn the_settings_page_before_enable_fails_instead_of_panicking() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gadget = gadget_with_data_dir(dir.path());

        let stats = gadget
            .stats("settings_stats")
            .expect_err("no state before enable");
        assert!(format!("{stats:#}").contains("not enabled"));
        let clear = gadget
            .settings_action("settings_clear_history")
            .expect_err("no state before enable");
        assert!(format!("{clear:#}").contains("not enabled"));
    }

    #[test]
    fn the_gadget_returns_its_settings_page() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gadget = gadget_with_data_dir(dir.path());

        assert_eq!(gadget.settings_page(), Some(settings_page::page()));
    }

    #[test]
    fn settings_stats_answers_the_rows_of_the_statistics_block() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (gadget, _) = enabled(dir.path());

        let rows = gadget
            .stats("settings_stats")
            .expect("an enabled gadget answers");

        assert_eq!(
            rows[0],
            StatLine {
                label: "Total entries".into(),
                value: "0".into()
            }
        );
        assert_eq!(rows.last().expect("a storage row").label, "Storage used");
    }

    #[test]
    fn clearing_the_history_empties_it_and_reloads_the_open_views() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (gadget, notified) = enabled(dir.path());
        let state = gadget.state().expect("enabled");
        state
            .store_entry(
                "e1",
                "apple",
                &[formats::CapturedFormat {
                    format: "text".into(),
                    data: b"apple".to_vec(),
                }],
            )
            .expect("store an entry");

        gadget.previews.keep("e1", a_preview());

        let reply = gadget
            .settings_action("settings_clear_history")
            .expect("an enabled gadget answers");

        assert_eq!(reply, SettingsActionReply::default());
        assert!(!gadget.previews.has_ready("e1"));
        assert!(state.search_history(None).expect("reads").is_empty());
        assert_eq!(
            *notified.lock().expect("not poisoned"),
            [r#"{"view":"history","message":"HistoryChanged"}"#.to_owned()]
        );
    }

    #[test]
    fn the_settings_page_items_have_their_prefixed_names() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (gadget, _) = enabled(dir.path());

        let stats = gadget
            .stats("stats")
            .expect_err("only the settings page's prefixed names are items");
        assert!(
            format!("{stats:#}").contains("has no statistics \"stats\""),
            "{stats:#}"
        );
        let clear = gadget
            .settings_action("clear_history")
            .expect_err("only the settings page's prefixed names are items");
        assert!(
            format!("{clear:#}").contains("has no action \"clear_history\""),
            "{clear:#}"
        );
    }

    #[test]
    fn disable_releases_the_database_and_the_previews() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (gadget, _) = enabled(dir.path());
        assert!(gadget.stats("settings_stats").is_ok());
        gadget.previews.keep("e1", a_preview());

        gadget.disable();

        assert!(gadget.state.lock().expect("state not poisoned").is_none());
        assert!(gadget.stats("settings_stats").is_err());
        assert!(!gadget.previews.has_ready("e1"));
    }

    fn a_preview() -> preview::Preview {
        preview::Preview {
            png: Arc::from(&b"png"[..]),
            width: 1,
            height: 1,
        }
    }

    /// The shortcut's answer opens the history on the lane a running
    /// gadget's views get, and a copy the watcher stores reaches the open
    /// session as a new tree.
    #[test]
    fn the_shortcut_opens_a_history_that_follows_new_copies() {
        use crate::views::{OpenView, ViewMessage};
        use crate::wasm::native_ui::NativeViews;
        use torchsnap_gadget_ui::Effect;

        let dir = tempfile::tempdir().expect("tempdir");
        let (gadget, _) = enabled(dir.path());
        let collector = crate::console::Collector::new(true);
        let views = NativeViews::new(
            gadget.ui().expect("the clipboard has views"),
            PLUGIN_ID,
            collector.log().for_gadget(PLUGIN_ID),
        );
        views.start();
        let outcome = Gadget::handle_shortcut(&gadget, "open-clipboard").expect("runs");
        let [Effect::OpenView(request)] = &outcome.effects[..] else {
            panic!("one view to open, got {:?}", outcome.effects);
        };
        let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
        views
            .sessions()
            .expect("a started gadget has sessions")
            .open(
                OpenView {
                    view: request.view.clone(),
                    argument: request.argument.clone(),
                    query: request.query.clone().unwrap_or_default(),
                    stamp: None,
                    rebuild: false,
                    remembered: None,
                },
                sink,
            )
            .expect("opens");
        let mut next_keys = || {
            let message = crate::runtime::block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(10), messages.recv())
                    .await
                    .expect("a message comes")
                    .expect("the lane keeps the channel open")
            });
            let ViewMessage::Update { tree, .. } = message else {
                panic!("an update, got {message:?}");
            };
            tree.expect("a tree")
                .collection()
                .expect("a list")
                .items()
                .iter()
                .filter_map(|slot| slot.item().map(|item| item.key().to_owned()))
                .collect::<Vec<_>>()
        };
        assert!(next_keys().is_empty(), "the history starts empty");

        let capture = formats::CaptureResult {
            formats: vec![formats::CapturedFormat {
                format: "text".into(),
                data: b"copied".to_vec(),
            }],
            display_text: "copied".into(),
        };
        watcher::store_capture(&gadget.state().expect("enabled"), &capture, &gadget.views)
            .expect("stores");

        assert_eq!(next_keys().len(), 1, "the copy reached the open history");
        assert!(views.stop(std::time::Instant::now() + std::time::Duration::from_secs(10)));
    }

    #[test]
    fn a_retention_below_one_day_counts_as_one_day() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gadget = gadget_with_data_dir(dir.path());

        gadget.setting_changed("retentionDays", serde_json::json!(0));

        assert_eq!(gadget.retention_days.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn an_oversized_retention_saturates_instead_of_wrapping_to_zero() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gadget = gadget_with_data_dir(dir.path());

        gadget.setting_changed("retentionDays", serde_json::json!(4_294_967_296u64));

        assert_eq!(gadget.retention_days.load(Ordering::Relaxed), u32::MAX);
    }

    #[test]
    fn a_retention_in_range_is_used_as_is() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gadget = gadget_with_data_dir(dir.path());

        gadget.setting_changed("retentionDays", serde_json::json!(90));

        assert_eq!(gadget.retention_days.load(Ordering::Relaxed), 90);
    }

    #[test]
    fn a_retention_that_is_not_a_whole_number_is_ignored() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gadget = gadget_with_data_dir(dir.path());

        for value in [
            serde_json::json!(-5),
            serde_json::json!("7"),
            serde_json::json!(1.5),
        ] {
            gadget.setting_changed("retentionDays", value);
        }

        assert_eq!(gadget.retention_days.load(Ordering::Relaxed), 30);
    }
}
