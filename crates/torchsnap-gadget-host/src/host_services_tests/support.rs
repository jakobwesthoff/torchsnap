// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The helpers and doubles that several modules of these tests share.

use super::super::tests::{rows_of, scored_entry};
use super::super::*;
use std::sync::{LazyLock, Mutex};
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_base::settings::{Durability, FileSettingsStore};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::commands::types::{
    CatalogEntry, NativeOutcome, ScoredEntry, ViewRequest,
};
use torchsnap_gadget_services::host_api::gadget_contract::{GadgetShortcut, Search};
use torchsnap_gadget_services::host_api::host::testing::{RecordingHost, dirs_below};
use torchsnap_gadget_services::host_api::search_order::SearchOrder;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Actions;

// =========================================================
// A gadget with a shortcut, and the fixture
// =========================================================

/// A gadget that declares one shortcut and answers its press with a
/// fixed `NativeOutcome`.
pub(super) struct ShortcutGadget {
    pub(super) id: GadgetId,
    pub(super) on_press: Mutex<Option<NativeOutcome>>,
}

impl Search for ShortcutGadget {
    fn search(
        &self,
        _query: &str,
        _matched_prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        None
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for ShortcutGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    fn shortcuts(&self) -> Vec<GadgetShortcut> {
        vec![GadgetShortcut {
            id: "open".into(),
            label: "Open the thing".into(),
            default_shortcut: "Alt+T".into(),
            settings_key: "openShortcut".into(),
        }]
    }

    fn handle_shortcut(
        &self,
        _shortcut_id: &str,
        _stamp: Option<UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        self.on_press
            .lock()
            .expect("not poisoned")
            .take()
            .ok_or_else(|| anyhow::anyhow!("no answer configured"))
    }
}

pub(super) struct Fixture {
    pub(super) dir: tempfile::TempDir,
    pub(super) store: Arc<dyn SettingsStore>,
    pub(super) services: Arc<RecordingHost>,
    pub(super) host: GadgetHost,
}

pub(super) fn fixture() -> Fixture {
    fixture_in(tempfile::tempdir().expect("tempdir"))
}

/// A fixture over `dir`: its `settings.json`, if a run left one, is
/// what the host reads.
pub(super) fn fixture_in(dir: tempfile::TempDir) -> Fixture {
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(dir.path().join("settings.json"), Durability::Synced)
            .expect("opens settings"),
    );
    let notifier = SettingsNotifier::new();
    let frecency = Arc::new(
        FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("opens frecency"),
    );
    let services = Arc::new(RecordingHost::default());
    let host = GadgetHost::new(
        Arc::clone(&store),
        frecency,
        Arc::clone(&services) as Arc<dyn HostServices>,
    );
    Fixture {
        dir,
        store,
        services,
        host,
    }
}

/// A host taken out of its fixture, together with the fixture's
/// directory. The store creates that directory on a save, so a directory
/// removed while the host lives comes back and stays in the temp
/// directory.
pub(super) struct TestHost {
    // Declared first, so the host is dropped before its directory.
    pub(super) host: Arc<GadgetHost>,
    pub(super) dir: tempfile::TempDir,
}

impl std::ops::Deref for TestHost {
    type Target = Arc<GadgetHost>;

    fn deref(&self) -> &Self::Target {
        &self.host
    }
}

impl Fixture {
    pub(super) fn services(&self) -> Arc<dyn HostServices> {
        Arc::clone(&self.services) as Arc<dyn HostServices>
    }

    pub(super) fn clipboard_watch(&self) -> Arc<ClipboardWatchService> {
        Arc::clone(&self.host.clipboard_watch)
    }

    pub(super) fn add_gadget(&mut self, gadget: Arc<dyn Gadget>) {
        self.add_gadget_of_kind(gadget, GadgetSourceKind::Builtin);
    }

    pub(super) fn add_gadget_of_kind(&mut self, gadget: Arc<dyn Gadget>, kind: GadgetSourceKind) {
        let (shortcut_signal, _unread) = mpsc::channel(1);
        self.host.slots.push(GadgetSlot::new(
            gadget,
            kind,
            SlotLinks {
                status: Arc::clone(&self.host.status),
                store: Arc::clone(&self.store),
                shortcut_signal,
                restarts: self.host.restart_tx.clone(),
                clock: Arc::new(torchsnap_gadget_runtime::runtime::clock::SystemClock),
                bundled_dev_ids: Arc::clone(&self.host.bundled_dev_ids),
                refresh: Arc::clone(&self.host.refresh),
            },
            Collector::new(false).log(),
        ));
    }

    pub(super) fn context(&self) -> ProvisioningContext {
        let notifier = SettingsNotifier::new();
        ProvisioningContext {
            dirs: Arc::new(dirs_below(self.dir.path())),
            paths: Arc::new(dirs_below(self.dir.path()).platform_paths()),
            store: Arc::clone(&self.store),
            frecency: Arc::clone(&self.host.frecency),
            icon_cache: Arc::new(IconCache::new(self.dir.path().join("icons"))),
            metadata_service: Arc::new(
                WebsiteMetadataService::new(self.dir.path().join("metadata"), &notifier, 30)
                    .expect("metadata service"),
            ),
            migration_limit: super::super::MIGRATION_TIMEOUT,
            command_profile: torchsnap_gadget_services::caps::CommandProfile::macos(
                std::env::temp_dir(),
            ),
        }
    }
}

// =========================================================
// Crashes and starts of registered gadgets
// =========================================================

/// A gadget that hands the crash hook the host installed to the test
/// and reports each `enable()`.
pub(super) struct CrashingGadget {
    pub(super) hook: Arc<
        std::sync::Mutex<Option<torchsnap_gadget_services::host_api::gadget_contract::CrashHook>>,
    >,
    pub(super) notes: Arc<
        std::sync::Mutex<Option<torchsnap_gadget_services::host_api::gadget_status::HostNotes>>,
    >,
    pub(super) enables: Arc<std::sync::atomic::AtomicUsize>,
    pub(super) enabled: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
}

/// What the test keeps of a [`CrashingGadget`] the host owns.
pub(super) struct CrashingProbe {
    pub(super) hook: Arc<
        std::sync::Mutex<Option<torchsnap_gadget_services::host_api::gadget_contract::CrashHook>>,
    >,
    pub(super) notes: Arc<
        std::sync::Mutex<Option<torchsnap_gadget_services::host_api::gadget_status::HostNotes>>,
    >,
    pub(super) enables: Arc<std::sync::atomic::AtomicUsize>,
    pub(super) enabled: std::sync::mpsc::Receiver<()>,
}

pub(super) fn crashing_gadget() -> (CrashingGadget, CrashingProbe) {
    let hook = Arc::new(std::sync::Mutex::new(None));
    let notes = Arc::new(std::sync::Mutex::new(None));
    let enables = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (enabled_tx, enabled_rx) = std::sync::mpsc::channel();
    (
        CrashingGadget {
            hook: Arc::clone(&hook),
            notes: Arc::clone(&notes),
            enables: Arc::clone(&enables),
            enabled: std::sync::Mutex::new(enabled_tx),
        },
        CrashingProbe {
            hook,
            notes,
            enables,
            enabled: enabled_rx,
        },
    )
}

impl CrashingProbe {
    /// Call the hook the host installed, as the gadget does when it
    /// crashed.
    pub(super) fn crash(&self, cause: &str) -> bool {
        let hook = self
            .hook
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host installed a crash hook");
        hook(cause.to_string(), None)
    }

    /// Crash as often as a gadget may before the next crash turns it off.
    pub(super) fn use_up_restarts(&self) {
        for _ in 0..3 {
            self.crash("an earlier crash");
        }
    }

    pub(super) fn enables(&self) -> usize {
        self.enables.load(Ordering::SeqCst)
    }
}

impl Search for CrashingGadget {
    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for CrashingGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("crasher"));
        &ID
    }

    fn enable(&self) -> anyhow::Result<()> {
        self.enables.fetch_add(1, Ordering::SeqCst);
        torchsnap_base::best_effort::discard(
            self.enabled.lock().expect("not poisoned").send(()),
            "a test that does not wait for the start drops the receiver",
        );
        Ok(())
    }

    fn set_crash_hook(
        &self,
        hook: torchsnap_gadget_services::host_api::gadget_contract::CrashHook,
    ) {
        *self.hook.lock().expect("not poisoned") = Some(hook);
    }

    fn set_host_notes(&self, notes: torchsnap_gadget_services::host_api::gadget_status::HostNotes) {
        *self.notes.lock().expect("not poisoned") = Some(notes);
    }
}

/// Registers a [`CrashingGadget`] on the host of `fixture`.
pub(super) fn register_crasher(fixture: &mut Fixture) -> CrashingProbe {
    let (gadget, probe) = crashing_gadget();
    fixture
        .host
        .register_with_caps(
            &gid("crasher"),
            vec![],
            &fixture.context(),
            None,
            move |_caps| Ok(gadget),
            GadgetSourceKind::Builtin,
        )
        .expect("registers");
    probe
}

// =========================================================
// User stamps
// =========================================================

/// A gadget that writes down the stamps its calls came with and keeps
/// the sink the host gave it.
pub(super) struct StampGadget {
    pub(super) seen: Arc<Mutex<Vec<String>>>,
    pub(super) sink: SinkSlot,
}

impl Search for StampGadget {
    fn execute(
        &self,
        command: &str,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        self.seen
            .lock()
            .expect("not poisoned")
            .push(format!("execute {command} {:?}", stamp.map(|s| s.value)));
        Ok(NativeOutcome::none())
    }
}

impl Gadget for StampGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("stamper"));
        &ID
    }

    fn shortcuts(&self) -> Vec<GadgetShortcut> {
        vec![GadgetShortcut {
            id: "open".into(),
            label: "Open".into(),
            default_shortcut: "Alt+T".into(),
            settings_key: "openShortcut".into(),
        }]
    }

    fn handle_shortcut(
        &self,
        shortcut_id: &str,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        self.seen.lock().expect("not poisoned").push(format!(
            "shortcut {shortcut_id} {:?}",
            stamp.map(|s| s.value)
        ));
        Ok(NativeOutcome::none())
    }

    fn settings_action(
        &self,
        item: &str,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply>
    {
        self.seen.lock().expect("not poisoned").push(format!(
            "settings action {item} {:?}",
            stamp.map(|s| s.value)
        ));
        Ok(Default::default())
    }

    fn set_effect_sink(
        &self,
        sink: Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink>,
    ) {
        *self.sink.lock().expect("not poisoned") = Some(sink);
    }
}

/// Where a [`StampGadget`] keeps the sink the host gave it.
pub(super) type SinkSlot = Arc<
    Mutex<Option<Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink>>>,
>;

pub(super) fn stamp_fixture() -> (Fixture, Arc<Mutex<Vec<String>>>, SinkSlot) {
    let mut fixture = fixture();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::new(Mutex::new(None));
    fixture.add_gadget(Arc::new(StampGadget {
        seen: Arc::clone(&seen),
        sink: Arc::clone(&sink),
    }));
    (fixture, seen, sink)
}

// =========================================================
// Problems a gadget reports
// =========================================================

/// The sink the host gave the gadget of [`stamp_fixture`], once the
/// host started.
pub(super) fn started_sink(
    fixture: &mut Fixture,
    sink: &SinkSlot,
) -> Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink> {
    fixture.host.initialize_and_start();
    sink.lock()
        .expect("not poisoned")
        .clone()
        .expect("the host gave the gadget a sink")
}

// =========================================================
// Refreshing a gadget's search results
// =========================================================

/// What a [`RefreshGadget`] does at its next `search`.
#[derive(Default)]
pub(super) struct SearchGate {
    /// Told when the call started.
    pub(super) entered: Option<std::sync::mpsc::Sender<()>>,
    /// The call waits for this before it answers.
    pub(super) release: Option<std::sync::mpsc::Receiver<()>>,
}

impl SearchGate {
    /// Arms `gate` for the next call: what says that it started, and what
    /// releases it.
    fn hold(gate: &Mutex<Self>) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        *gate.lock().expect("not poisoned") = Self {
            entered: Some(entered_tx),
            release: Some(release_rx),
        };
        (entered_rx, release_tx)
    }

    /// Announces the call and holds it, when a test armed the gate.
    fn pass(gate: &Mutex<Self>) {
        let gate = std::mem::take(&mut *gate.lock().expect("not poisoned"));
        if let Some(entered) = gate.entered {
            torchsnap_base::best_effort::discard(entered.send(()), "the test listens");
        }
        if let Some(release) = gate.release {
            release
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the test releases the call");
        }
    }
}

/// A gadget that answers every search with one entry named after how
/// often it was asked, claims the prefix `r:`, holds the catalog a test
/// gives it, and keeps the sink the host gave it.
pub(super) struct RefreshGadget {
    pub(super) calls: std::sync::atomic::AtomicUsize,
    pub(super) asked: Mutex<Vec<(String, Option<String>)>>,
    pub(super) gate: Mutex<SearchGate>,
    pub(super) sink: SinkSlot,
    /// How many of the next searches answer nothing, as a gadget that
    /// skipped them answers.
    pub(super) silent_searches: std::sync::atomic::AtomicUsize,
    /// The titles of its catalog entries, all of which hold "weather".
    pub(super) catalog: Mutex<Vec<String>>,
    /// What holds the next read of the catalog.
    pub(super) catalog_gate: Mutex<SearchGate>,
}

impl RefreshGadget {
    pub(super) fn new() -> (Arc<Self>, SinkSlot) {
        let sink: SinkSlot = Arc::default();
        let gadget = Arc::new(Self {
            calls: std::sync::atomic::AtomicUsize::new(0),
            asked: Mutex::default(),
            gate: Mutex::default(),
            sink: Arc::clone(&sink),
            silent_searches: std::sync::atomic::AtomicUsize::new(0),
            catalog: Mutex::default(),
            catalog_gate: Mutex::default(),
        });
        (gadget, sink)
    }

    /// The next `count` searches answer nothing.
    pub(super) fn answer_nothing_to(&self, count: usize) {
        self.silent_searches.store(count, Ordering::SeqCst);
    }

    pub(super) fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// The next `search` announces itself and waits to be released.
    pub(super) fn hold_next_search(
        &self,
    ) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        SearchGate::hold(&self.gate)
    }

    /// The next read of the catalog announces itself and waits to be
    /// released.
    pub(super) fn hold_next_catalog_read(
        &self,
    ) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        SearchGate::hold(&self.catalog_gate)
    }

    /// Replaces the catalog, without telling the host.
    pub(super) fn set_catalog(&self, titles: &[&str]) {
        *self.catalog.lock().expect("not poisoned") =
            titles.iter().map(|title| (*title).to_owned()).collect();
    }
}

impl Search for RefreshGadget {
    fn search(
        &self,
        query: &str,
        matched_prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        self.asked
            .lock()
            .expect("not poisoned")
            .push((query.to_owned(), matched_prefix.map(str::to_owned)));
        SearchGate::pass(&self.gate);
        let silent = self
            .silent_searches
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .is_ok();
        if silent {
            return None;
        }
        Some(GadgetResponse::Results(vec![scored_entry(
            &format!("answer {call}"),
            100,
        )]))
    }

    fn entries(&self) -> Arc<[CatalogEntry]> {
        // Read before the gate, so a held read answers the list as it was
        // when it began.
        let titles = self.catalog.lock().expect("not poisoned").clone();
        SearchGate::pass(&self.catalog_gate);
        titles
            .into_iter()
            .map(|title| CatalogEntry {
                id: ItemId::new(title.as_str()),
                title,
                subtitle: None,
                icon: None,
                keywords: Vec::new(),
                actions: Actions::new().primary("Open", "open".to_owned()),
            })
            .collect()
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for RefreshGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("refresher"));
        &ID
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(["r:".to_owned()])
    }

    fn set_effect_sink(
        &self,
        sink: Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink>,
    ) {
        *self.sink.lock().expect("not poisoned") = Some(sink);
    }
}

/// The rows of the gadget `id`, as a source of a search.
pub(super) fn gadget_rows(id: &str) -> ResultSource {
    ResultSource::Gadget { id: gid(id) }
}

/// The messages a search sends, in order.
pub(super) type Received = Arc<Mutex<Vec<SearchMessage>>>;

pub(super) fn collecting_sink() -> (Arc<dyn ResultSink>, Received, std::sync::mpsc::Receiver<()>) {
    let received: Received = Arc::default();
    let kept = Arc::clone(&received);
    let (arrived_tx, arrived_rx) = std::sync::mpsc::channel();
    let sink: Arc<dyn ResultSink> = Arc::new(
        move |message: SearchMessage| -> Result<(), torchsnap_gadget_services::host_api::sinks::SinkClosed> {
            kept.lock().expect("not poisoned").push(message);
            torchsnap_base::best_effort::discard(
                arrived_tx.send(()),
                "the test may stop listening",
            );
            Ok(())
        },
    );
    (sink, received, arrived_rx)
}

/// The titles of a batch, joined by commas.
fn row_titles(hits: &Hits) -> String {
    rows_of(hits)
        .into_iter()
        .map(|row| row.inner.title)
        .collect::<Vec<_>>()
        .join(",")
}

/// The messages of a search as lines, rows and inline views alike, in
/// the order they came.
pub(super) fn messages_of(received: &Received) -> Vec<String> {
    received
        .lock()
        .expect("not poisoned")
        .iter()
        .map(|message| match message {
            SearchMessage::SearchResults { entries, .. } => {
                format!("results {}", row_titles(entries))
            }
            SearchMessage::Refreshed { source, entries } => format!(
                "refreshed {} {}",
                match source {
                    ResultSource::Gadget { id } => id.to_string(),
                    ResultSource::Catalog => "catalogs".to_owned(),
                },
                row_titles(entries)
            ),
            SearchMessage::Inline(None) => "inline none".to_owned(),
            SearchMessage::Inline(Some(view)) => format!(
                "inline {}/{}{}",
                view.offer.owner,
                view.offer.key,
                if view.refreshed { " (refreshed)" } else { "" }
            ),
            SearchMessage::Note { gadget, text } => format!("note {gadget} {text}"),
            SearchMessage::Done => "done".to_owned(),
        })
        .collect()
}

/// The row batches of a search and its end: [`messages_of`] without the
/// lines about the inline view and notes.
pub(super) fn titles(received: &Received) -> Vec<String> {
    messages_of(received)
        .into_iter()
        .filter(|line| !line.starts_with("inline") && !line.starts_with("note"))
        .collect()
}

// =========================================================
// What a search answer without rows means
// =========================================================

pub(super) fn entry_of(id: &str) -> ScoredEntry {
    ScoredEntry {
        id: ItemId::new(id),
        title: id.to_owned(),
        subtitle: None,
        icon: None,
        score: 1,
        title_positions: torchsnap_base::unicode::Utf16Positions::empty(),
        subtitle_positions: torchsnap_base::unicode::Utf16Positions::empty(),
        actions: Actions::new().primary("Open", id.to_owned()),
    }
}

// =========================================================
// Inline views
// =========================================================

pub(super) fn search_messages(host: &Arc<GadgetHost>, query: &str) -> (Received, Vec<String>) {
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(host.search(query, sink));
    let lines = messages_of(&received);
    (received, lines)
}

// =========================================================
// Effects of an executed action
// =========================================================

pub(super) fn outcome_of(effects: Vec<Effect>) -> NativeOutcome {
    NativeOutcome { effects, op: None }
}

pub(super) fn open_view(view: &str) -> Effect {
    Effect::OpenView(ViewRequest::named(view))
}

// =========================================================
// Shortcut registration
// =========================================================

pub(super) fn press(services: &RecordingHost, key: &str) {
    let on_press = services
        .registrations
        .lock()
        .expect("not poisoned")
        .iter()
        .find(|(registered, _)| registered == key)
        .map(|(_, on_press)| Arc::clone(on_press))
        .unwrap_or_else(|| panic!("{key} is registered"));
    on_press();
}

/// [`press_shortcut_answering`], and the fixture the press ran in.
pub(super) fn press_shortcut_answering_in(
    outcome: NativeOutcome,
) -> (
    Vec<String>,
    Vec<Arc<torchsnap_base::console::Record>>,
    Fixture,
) {
    press_shortcut_answering_after(outcome, |_| {})
}

/// [`press_shortcut_answering_in`] with `prepare` run on the host
/// before the press.
pub(super) fn press_shortcut_answering_after(
    outcome: NativeOutcome,
    prepare: impl FnOnce(&Fixture),
) -> (
    Vec<String>,
    Vec<Arc<torchsnap_base::console::Record>>,
    Fixture,
) {
    let mut fixture = fixture();
    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
    fixture.add_gadget(Arc::new(ShortcutGadget {
        id: gid("things"),
        on_press: Mutex::new(Some(outcome)),
    }));
    let collector = Collector::new(true);
    fixture.host.set_console(collector.log());
    fixture.host.register_all_shortcuts();
    prepare(&fixture);

    press(&fixture.services, "gadgets.things.openShortcut");

    let records = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.effect")
        .collect();
    (fixture.services.calls(), records, fixture)
}
