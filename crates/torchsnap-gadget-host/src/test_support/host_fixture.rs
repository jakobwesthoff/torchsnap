// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The helpers and doubles that several modules of these tests share.

use crate::lifecycle::{SlotLinks, build_slot};
use crate::test_support::mock_gadget::rows_of;
use crate::test_support::mock_gadget::rows_only;
use crate::test_support::mock_gadget::scored_entry;
use crate::{GadgetHost, ProvisioningContext};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::{LazyLock, Mutex};
use tokio::sync::mpsc;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_base::console::{Collector, Log};
use torchsnap_base::settings::SettingsStore;
use torchsnap_base::settings::keys::GlobalShortcut;
use torchsnap_base::settings::keys::SettingKey as _;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_base::settings::{Durability, FileSettingsStore};
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_manifest::{GadgetId, ItemId};
use torchsnap_gadget_runtime::bridge::WasmGadgetBridge;
use torchsnap_gadget_runtime::runtime::CachedComponent;
use torchsnap_gadget_runtime::runtime::Compiler;
use torchsnap_gadget_runtime::runtime::WasmRuntime;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;
use torchsnap_gadget_services::gadget_source::source::GadgetSource;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::commands::types::{
    ActionOutcome, CatalogEntry, Effect, ScoredEntry, ViewRequest,
};
use torchsnap_gadget_services::host_api::commands::types::{
    GadgetResponse, Hits, ResultSource, SearchMessage,
};
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, GadgetShortcut, HostLinks};
use torchsnap_gadget_services::host_api::host::testing::{RecordingHost, dirs_below};
use torchsnap_gadget_services::host_api::search_order::SearchOrder;
use torchsnap_gadget_services::host_api::sinks::ResultSink;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;
use torchsnap_ui_kit::Actions;

// =========================================================
// A gadget with a shortcut, and the fixture
// =========================================================

/// A gadget that declares one shortcut and answers its press with a
/// fixed `ActionOutcome`.
pub(crate) struct ShortcutGadget {
    pub(crate) id: GadgetId,
    pub(crate) on_press: Mutex<Option<ActionOutcome>>,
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
    ) -> anyhow::Result<ActionOutcome> {
        self.on_press
            .lock()
            .expect("not poisoned")
            .take()
            .ok_or_else(|| anyhow::anyhow!("no answer configured"))
    }

    fn search(
        &self,
        _query: &str,
        _matched_prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        None
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
    }
}

pub(crate) struct Fixture {
    pub(crate) dir: tempfile::TempDir,
    pub(crate) store: Arc<dyn SettingsStore>,
    pub(crate) services: Arc<RecordingHost>,
    pub(crate) host: GadgetHost,
}

pub(crate) fn fixture() -> Fixture {
    fixture_in(tempfile::tempdir().expect("tempdir"))
}

/// A fixture over `dir`: its `settings.json`, if a run left one, is
/// what the host reads.
pub(crate) fn fixture_in(dir: tempfile::TempDir) -> Fixture {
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
        services.clone(),
        services.clone(),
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
pub(crate) struct TestHost {
    // Declared first, so the host is dropped before its directory.
    pub(crate) host: Arc<GadgetHost>,
    pub(crate) dir: tempfile::TempDir,
}

impl std::ops::Deref for TestHost {
    type Target = Arc<GadgetHost>;

    fn deref(&self) -> &Self::Target {
        &self.host
    }
}

impl Fixture {
    pub(crate) fn add_gadget(&mut self, gadget: Arc<dyn Gadget>) -> HostLinks {
        self.add_gadget_of_kind(gadget, GadgetSourceKind::System)
    }

    /// Adds `gadget` in a slot of its own and returns the links the slot
    /// gave it.
    pub(crate) fn add_gadget_of_kind(
        &mut self,
        gadget: Arc<dyn Gadget>,
        kind: GadgetSourceKind,
    ) -> HostLinks {
        let (shortcut_signal, _unread) = mpsc::channel(1);
        let id = gadget.id().clone();
        let mut given = None;
        let slot = build_slot(
            &id,
            kind,
            SlotLinks {
                shortcut_signal,
                ..self.host.slot_links()
            },
            Collector::new(false).log(),
            |links| {
                given = Some(links);
                Ok(gadget)
            },
        )
        .expect("the gadget is there already");
        self.host.slots.push(slot);
        given.expect("a slot is built with links")
    }

    /// [`Fixture::add_gadget`] that keeps the gadget's effect sink in
    /// `sink`.
    pub(crate) fn add_gadget_keeping_sink(&mut self, gadget: Arc<dyn Gadget>, sink: &SinkSlot) {
        let links = self.add_gadget(gadget);
        *sink.lock().expect("not poisoned") = Some(links.effects);
    }

    pub(crate) fn context(&self) -> ProvisioningContext {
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

/// A gadget that reports each `enable()`.
pub(crate) struct CrashingGadget {
    pub(crate) enables: Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) enabled: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
}

/// What the test keeps of a [`CrashingGadget`] the host owns.
pub(crate) struct CrashingProbe {
    pub(crate) hook: Arc<
        std::sync::Mutex<Option<torchsnap_gadget_services::host_api::gadget_contract::CrashHook>>,
    >,
    pub(crate) notes: Arc<
        std::sync::Mutex<Option<torchsnap_gadget_services::host_api::gadget_status::HostNotes>>,
    >,
    pub(crate) enables: Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) enabled: std::sync::mpsc::Receiver<()>,
}

pub(crate) fn crashing_gadget() -> (CrashingGadget, CrashingProbe) {
    let hook = Arc::new(std::sync::Mutex::new(None));
    let notes = Arc::new(std::sync::Mutex::new(None));
    // Both are filled where the gadget is registered.
    let enables = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (enabled_tx, enabled_rx) = std::sync::mpsc::channel();
    (
        CrashingGadget {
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
    pub(crate) fn crash(&self, cause: &str) -> bool {
        let hook = self
            .hook
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host installed a crash hook");
        hook(cause.to_string())
    }

    /// Crash as often as a gadget may before the next crash turns it off.
    pub(crate) fn use_up_restarts(&self) {
        for _ in 0..3 {
            self.crash("an earlier crash");
        }
    }

    pub(crate) fn enables(&self) -> usize {
        self.enables.load(Ordering::SeqCst)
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

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
    }
}

/// Registers a [`CrashingGadget`] on the host of `fixture`.
pub(crate) fn register_crasher(fixture: &mut Fixture) -> CrashingProbe {
    let (gadget, probe) = crashing_gadget();
    let (hook, notes) = (Arc::clone(&probe.hook), Arc::clone(&probe.notes));
    fixture
        .host
        .register_with_caps(
            &gid("crasher"),
            vec![],
            &fixture.context(),
            None,
            move |_caps, links| {
                *hook.lock().expect("not poisoned") = Some(links.crash_hook);
                *notes.lock().expect("not poisoned") = Some(links.notes);
                Ok(gadget)
            },
            GadgetSourceKind::System,
        )
        .expect("registers");
    probe
}

// =========================================================
// User stamps
// =========================================================

/// A gadget that writes down the stamps its calls came with.
pub(crate) struct StampGadget {
    pub(crate) seen: Arc<Mutex<Vec<String>>>,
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
    ) -> anyhow::Result<ActionOutcome> {
        self.seen.lock().expect("not poisoned").push(format!(
            "shortcut {shortcut_id} {:?}",
            stamp.map(|s| s.value)
        ));
        Ok(ActionOutcome::none())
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

    fn execute(
        &self,
        command: &str,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<ActionOutcome> {
        self.seen
            .lock()
            .expect("not poisoned")
            .push(format!("execute {command} {:?}", stamp.map(|s| s.value)));
        Ok(ActionOutcome::none())
    }
}

/// Where a [`StampGadget`] keeps the sink the host gave it.
pub(crate) type SinkSlot = Arc<
    Mutex<Option<Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink>>>,
>;

pub(crate) fn stamp_fixture() -> (Fixture, Arc<Mutex<Vec<String>>>, SinkSlot) {
    stamp_fixture_on(fixture())
}

/// [`stamp_fixture`] whose host writes its records to `console`, which a
/// sink takes over when its gadget is added.
pub(crate) fn stamp_fixture_logging_to(
    console: Log,
) -> (Fixture, Arc<Mutex<Vec<String>>>, SinkSlot) {
    let mut fixture = fixture();
    fixture.host.set_console(console);
    stamp_fixture_on(fixture)
}

fn stamp_fixture_on(mut fixture: Fixture) -> (Fixture, Arc<Mutex<Vec<String>>>, SinkSlot) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = SinkSlot::default();
    fixture.add_gadget_keeping_sink(
        Arc::new(StampGadget {
            seen: Arc::clone(&seen),
        }),
        &sink,
    );
    (fixture, seen, sink)
}

// =========================================================
// Problems a gadget reports
// =========================================================

/// The sink the host gave the gadget of [`stamp_fixture`], once the
/// host started.
pub(crate) fn started_sink(
    fixture: &mut Fixture,
    sink: &SinkSlot,
) -> Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink> {
    fixture.host.initialize();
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
pub(crate) struct SearchGate {
    /// Told when the call started.
    pub(crate) entered: Option<std::sync::mpsc::Sender<()>>,
    /// The call waits for this before it answers.
    pub(crate) release: Option<std::sync::mpsc::Receiver<()>>,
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
/// often it was asked, claims the prefix `r:` and holds the catalog a test
/// gives it.
pub(crate) struct RefreshGadget {
    pub(crate) calls: std::sync::atomic::AtomicUsize,
    pub(crate) asked: Mutex<Vec<(String, Option<String>)>>,
    pub(crate) gate: Mutex<SearchGate>,
    /// How many of the next searches answer nothing, as a gadget that
    /// skipped them answers.
    pub(crate) silent_searches: std::sync::atomic::AtomicUsize,
    /// The titles of its catalog entries, all of which hold "weather".
    pub(crate) catalog: Mutex<Vec<String>>,
    /// What holds the next read of the catalog.
    pub(crate) catalog_gate: Mutex<SearchGate>,
}

impl RefreshGadget {
    /// The gadget, and the slot for its sink, which
    /// [`Fixture::add_gadget_keeping_sink`] fills.
    pub(crate) fn new() -> (Arc<Self>, SinkSlot) {
        let sink: SinkSlot = Arc::default();
        let gadget = Arc::new(Self {
            calls: std::sync::atomic::AtomicUsize::new(0),
            asked: Mutex::default(),
            gate: Mutex::default(),
            silent_searches: std::sync::atomic::AtomicUsize::new(0),
            catalog: Mutex::default(),
            catalog_gate: Mutex::default(),
        });
        (gadget, sink)
    }

    /// The next `count` searches answer nothing.
    pub(crate) fn answer_nothing_to(&self, count: usize) {
        self.silent_searches.store(count, Ordering::SeqCst);
    }

    pub(crate) fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// The next `search` announces itself and waits to be released.
    pub(crate) fn hold_next_search(
        &self,
    ) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        SearchGate::hold(&self.gate)
    }

    /// The next read of the catalog announces itself and waits to be
    /// released.
    pub(crate) fn hold_next_catalog_read(
        &self,
    ) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        SearchGate::hold(&self.catalog_gate)
    }

    /// Replaces the catalog, without telling the host.
    pub(crate) fn set_catalog(&self, titles: &[&str]) {
        *self.catalog.lock().expect("not poisoned") =
            titles.iter().map(|title| (*title).to_owned()).collect();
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
        Some(rows_only(vec![scored_entry(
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

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
    }
}

/// The rows of the gadget `id`, as a source of a search.
pub(crate) fn gadget_rows(id: &str) -> ResultSource {
    ResultSource::Gadget { id: gid(id) }
}

/// The messages a search sends, in order.
pub(crate) type Received = Arc<Mutex<Vec<SearchMessage>>>;

pub(crate) fn collecting_sink() -> (Arc<dyn ResultSink>, Received, std::sync::mpsc::Receiver<()>) {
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
pub(crate) fn messages_of(received: &Received) -> Vec<String> {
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
pub(crate) fn titles(received: &Received) -> Vec<String> {
    messages_of(received)
        .into_iter()
        .filter(|line| !line.starts_with("inline") && !line.starts_with("note"))
        .collect()
}

// =========================================================
// What a search answer without rows means
// =========================================================

pub(crate) fn entry_of(id: &str) -> ScoredEntry {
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
// Searches
// =========================================================

impl GadgetHost {
    /// A search from its beginning to its end, for the tests in which no
    /// other one comes between.
    pub(crate) async fn search(&self, query: &str, sink: Arc<dyn ResultSink>) {
        let search = self.begin_search(sink);
        self.run_search(search, query).await;
    }
}

// =========================================================
// Inline views
// =========================================================

pub(crate) fn search_messages(host: &Arc<GadgetHost>, query: &str) -> (Received, Vec<String>) {
    let (sink, received, _arrived) = collecting_sink();
    torchsnap_base::runtime::block_on(host.search(query, sink));
    let lines = messages_of(&received);
    (received, lines)
}

// =========================================================
// Effects of an executed action
// =========================================================

pub(crate) fn outcome_of(effects: Vec<Effect>) -> ActionOutcome {
    ActionOutcome { effects, op: None }
}

pub(crate) fn open_view(view: &str) -> Effect {
    Effect::OpenView(ViewRequest::named(view))
}

// =========================================================
// Shortcut registration
// =========================================================

pub(crate) fn press(services: &RecordingHost, key: &str) {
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
pub(crate) fn press_shortcut_answering_in(
    outcome: ActionOutcome,
) -> (
    Vec<String>,
    Vec<Arc<torchsnap_base::console::Record>>,
    Fixture,
) {
    press_shortcut_answering_after(outcome, |_| {})
}

/// [`press_shortcut_answering_in`] with `prepare` run on the host
/// before the press.
pub(crate) fn press_shortcut_answering_after(
    outcome: ActionOutcome,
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

/// The source of the test component in the runtime's fixture folder `name`.
pub(crate) fn fixture_source(name: &str) -> Arc<dyn GadgetSource + Send + Sync> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../torchsnap-gadget-runtime/tests/fixtures")
        .join(name);
    Arc::new(DirectorySource::open(&folder).expect("the fixture opens"))
}

/// A fixture whose host holds the WASM gadget of `source` and nothing else,
/// with its collector.
pub(crate) fn registered_from(
    source: Arc<dyn GadgetSource + Send + Sync>,
) -> (Fixture, torchsnap_base::console::Collector) {
    let (mut fixture, collector) = collecting_fixture();
    register_on(&mut fixture, source);
    (fixture, collector)
}

/// A fixture without gadgets whose host writes to the returned collector.
pub(crate) fn collecting_fixture() -> (Fixture, torchsnap_base::console::Collector) {
    let mut fixture = fixture();
    // The app stores a global shortcut at its first start, and a host
    // without one warns that it is missing.
    fixture
        .store
        .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
    let (console, collector) = collecting_console();
    fixture.host.set_console(console);
    (fixture, collector)
}

/// Registers the WASM gadget of `source` on the fixture's host, as the
/// loader registers one.
pub(crate) fn register_on(fixture: &mut Fixture, source: Arc<dyn GadgetSource + Send + Sync>) {
    let console = fixture.host.console().clone();
    let context = fixture.context();

    let manifest = source.manifest().clone();
    let requests = WasmGadgetBridge::cap_requests_from_manifest(&manifest, source.as_ref())
        .expect("the capability requests resolve");
    let runtime = Arc::new(WasmRuntime::new(Compiler::InProcess).expect("the runtime builds"));
    let wasm = source.read_wasm().expect("the component reads");
    let compile_cache = torchsnap_test_support::compile_cache::dir_for(&wasm, |dir| {
        let mut cached = CachedComponent::new(
            Arc::clone(&runtime),
            console.clone(),
            Arc::clone(&source),
            dir.to_path_buf(),
        );
        // A gadget that does not compile fails where it registers.
        drop(cached.acquire());
    });
    fixture
        .host
        .register_with_caps::<WasmGadgetBridge, _>(
            &manifest.gadget.id.clone(),
            requests,
            &context,
            Some(source.root_path()),
            |caps, links| {
                WasmGadgetBridge::new(
                    manifest,
                    Arc::clone(&runtime),
                    links,
                    Arc::clone(&source),
                    compile_cache,
                    caps,
                )
            },
            GadgetSourceKind::System,
        )
        .expect("the gadget registers");
}

/// Runs `start` of a host over `fixture` the way the app does and
/// returns the host.
pub(crate) fn started(mut fixture: Fixture) -> TestHost {
    fixture.host.initialize();
    let host = Arc::new(fixture.host);
    host.start_gadgets();
    TestHost {
        host,
        dir: fixture.dir,
    }
}

// =========================================================
// User stamps
// =========================================================

pub(crate) fn stamp_of(
    value: u64,
    age: std::time::Duration,
) -> torchsnap_gadget_services::host_api::user_stamp::UserStamp {
    torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value,
        user_event_at: std::time::Instant::now()
            .checked_sub(age)
            .expect("the clock has run for longer than the age"),
    }
}

pub(crate) fn start(fixture: &mut Fixture) {
    fixture.host.initialize();
    for slot in &fixture.host.slots {
        slot.start();
    }
}
