// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget Host
//
// Central authority for the gadget lifecycle. Owns all gadget
// references and is the single entry point for:
//
// - Registration (register)
// - Settings initialization (Phase 1: synchronous defaults)
// - Parallel gadget enable (Phase 2: tokio spawn_blocking)
// - Host-managed enable/disable via `enabled.<id>` keys
// - Restart of a crashed gadget
// - Settings change dispatch via CoalescingDispatcher
// - Global shortcut registration and reactive re-registration
// - Search routing (catalog matching + prefix matching)
// - Action execution and message routing
// - Shutdown (disable all gadgets)
//
// Shared as `Arc<GadgetHost>`, no Mutex needed
// since all fields are either immutable after init or use
// interior mutability (AtomicBool, watch channels).
// =========================================================

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use torchsnap_base::app_dirs::{AppDirs, gadget_database_path, gadget_home_dir};
use torchsnap_base::paths::PlatformPaths;
use torchsnap_gadget_services::clipboard_watch::ClipboardWatchService;
use torchsnap_ui_kit::Slot;

use anyhow::Context as _;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

use torchsnap_base::console::{Collector, Log};
use torchsnap_base::error::SharedError;
use torchsnap_base::settings::coalescing_dispatcher::CoalescingDispatcher;
use torchsnap_base::settings::keys::{GlobalShortcut, SettingKey as _};
use torchsnap_base::settings::{
    GadgetKey, SettingsInit, SettingsStore, enabled_key, gadget_key_prefix, gadget_setting_key,
    parse_gadget_key,
};
use torchsnap_gadget_manifest::{EntryRef, GadgetId, ItemId};
use torchsnap_gadget_runtime::gadget_notes::GadgetNotes;
use torchsnap_gadget_runtime::runtime::clock::{Clock, SystemClock};
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::commands::types::{
    CatalogHit, Effect, GadgetResponse, Hits, InlineAnswer, InlineOffer, InlineView, ResultSource,
    SearchMessage, SourcedEntry,
};
use torchsnap_gadget_services::host_api::frecency::{FrecencyStore, FrecencyTarget};
use torchsnap_gadget_services::host_api::gadget_contract::{
    CrashHook, Gadget, GadgetEffectSink, PrefixClaim,
};
use torchsnap_gadget_services::host_api::gadget_status::{GadgetStatus, GadgetStatusStore};
use torchsnap_gadget_services::host_api::host::{HostServices, ShortcutRegistration};
use torchsnap_gadget_services::host_api::search_order::{SearchGeneration, SearchOrder};
use torchsnap_gadget_services::host_api::shortcuts::{Shortcut, ShortcutProblem};
use torchsnap_gadget_services::host_api::sinks::ResultSink;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;

use lifecycle::{apply_enabled_setting, retry_with, start_anew, start_gadget};
use restart::{AfterCrash, CrashLimit};
use search_refresh::{RefreshHub, Searched};

/// Registers the built-in gadgets and loads the WASM gadgets into a
/// [`GadgetHost`].
mod discovery;
mod entry_store;
pub mod gadget_loader;
mod inline_pool;
mod lifecycle;
mod restart;
mod search_refresh;
pub mod settings_dispatch;
mod shortcuts;

use entry_store::{EntryStore, InlineUnresolved};
use inline_pool::InlinePool;
use shortcuts::{ShortcutPlan, ShortcutProblems, ShortcutRequest, plan_shortcuts};

#[cfg(test)]
mod error_texts;
#[cfg(test)]
mod page_error_texts;

// =========================================================
// ProvisioningContext — host-internal
// =========================================================

/// Bundled runtime context for building gadget capabilities.
///
/// Host-internal: gadgets never see this struct. The app builds it
/// when it starts and passes it to `register_with_caps` and
/// `initialize_and_start`. The capabilities that call the system get
/// the host services from the [`GadgetHost`] itself.
pub struct ProvisioningContext {
    pub dirs: Arc<AppDirs>,
    /// The directories of `dirs` that a gadget's rules can name. The
    /// install review checks the rules against the same value.
    pub paths: Arc<PlatformPaths>,
    pub store: Arc<dyn SettingsStore>,
    pub frecency: Arc<FrecencyStore>,
    pub icon_cache: Arc<IconCache>,
    pub metadata_service: Arc<WebsiteMetadataService>,
    /// How long the migrations of one open of a gadget's database may run.
    /// The app passes [`MIGRATION_TIMEOUT`].
    pub migration_limit: std::time::Duration,
    /// What running a gadget's program differs in per system.
    pub command_profile: torchsnap_gadget_services::caps::CommandProfile,
}

impl Clone for ProvisioningContext {
    fn clone(&self) -> Self {
        Self {
            dirs: Arc::clone(&self.dirs),
            paths: Arc::clone(&self.paths),
            store: Arc::clone(&self.store),
            frecency: Arc::clone(&self.frecency),
            icon_cache: Arc::clone(&self.icon_cache),
            metadata_service: Arc::clone(&self.metadata_service),
            migration_limit: self.migration_limit,
            command_profile: self.command_profile.clone(),
        }
    }
}

// =========================================================
// Internal Helpers
// =========================================================

/// Whether an answer carries a batch of rows for the launcher. A gadget
/// that sends no rows tree takes no part in the list: no batch evicts or
/// replaces anything, so on a refresh its rows stay. A rows tree with no
/// items is a batch that evicts.
fn sends_a_batch(response: &GadgetResponse) -> bool {
    !matches!(response, GadgetResponse::WithInline { results: None, .. })
}

/// Takes the inline part out of an answer, leaving the rows part.
fn take_inline(response: &mut GadgetResponse) -> InlineAnswer {
    match response {
        GadgetResponse::WithInline { inline, .. } => std::mem::replace(inline, InlineAnswer::None),
        _ => InlineAnswer::None,
    }
}

/// How the rows of one gadget's answer are sorted.
#[derive(Clone, Copy)]
enum RowOrder {
    /// One gadget answers behind its prefix: by score alone and stably, so
    /// its own order holds among equal scores.
    OfTheGadget,
    /// The rows go into one list with other gadgets' rows.
    Merged,
}

/// The inline view on screen for the search of `generation`, and what
/// decides which one that is.
#[derive(Default)]
struct InlineState {
    generation: Option<SearchGeneration>,
    pool: InlinePool,
    /// The winner the launcher was last told about, with its serial.
    shown: Option<(u64, Arc<InlineOffer>)>,
    /// A message about the inline was sent in this search.
    sent: bool,
}

// =========================================================
// Gadget construction
// =========================================================

/// Construct a gadget from its provisioned caps and wrap it in a slot
/// that reports to the host through `links`.
fn build_slot<G, F>(
    caps: Arc<torchsnap_gadget_services::caps::ProvisionedCaps>,
    factory: F,
    source_kind: GadgetSourceKind,
    links: SlotLinks,
    console: Log,
) -> anyhow::Result<GadgetSlot>
where
    G: Gadget + 'static,
    F: FnOnce(Arc<torchsnap_gadget_services::caps::ProvisionedCaps>) -> anyhow::Result<G>,
{
    let gadget = factory(caps).context("construct the gadget")?;
    Ok(GadgetSlot::new(
        Arc::new(gadget) as Arc<dyn Gadget>,
        source_kind,
        links,
        console,
    ))
}

// =========================================================
// Shortcut dispatch
// =========================================================

fn dispatch_shortcut(
    services: &dyn HostServices,
    status: &GadgetStatusStore,
    refresh: &RefreshHub,
    console: &Log,
    target: &ShortcutTarget,
) {
    match target {
        ShortcutTarget::Launcher => services.on_launcher_shortcut(),
        ShortcutTarget::Gadget {
            gadget_id,
            shortcut_id,
            owner,
        } => match owner.handle_shortcut(shortcut_id, services.interaction_stamp()) {
            Ok(outcome) => {
                apply_effects(
                    services,
                    status,
                    refresh,
                    &console.with_op(outcome.op),
                    gadget_id,
                    EntryPoint::Shortcut,
                    outcome.effects,
                );
            }
            Err(e) => {
                torchsnap_base::record!(
                    console.for_gadget(gadget_id.as_str()),
                    Error,
                    "gadget.shortcut",
                    shortcut = shortcut_id;
                    "Shortcut {shortcut_id} of {gadget_id} failed: {e:#}"
                );
            }
        },
    }
}

// =========================================================
// Effects of a gadget's background calls
// =========================================================

/// Keeps what a gadget reported as wrong for Settings, cleaned of
/// characters that do not belong in a line and cut to a length the page
/// can show.
fn report_problem(status: &GadgetStatusStore, gadget_id: &GadgetId, text: String) {
    status.set_problem(
        gadget_id,
        Some(torchsnap_gadget_services::host_api::gadget_status::clean_problem_text(&text)),
    );
}

/// Hands the effects of a gadget's background calls to the host services.
struct ServicesSink {
    services: Arc<dyn HostServices>,
    status: Arc<GadgetStatusStore>,
    refresh: Arc<RefreshHub>,
    console: Log,
}

impl GadgetEffectSink for ServicesSink {
    /// A stamp that outlived [`UserStamp::TTL`] while the effects
    /// travelled is no stamp, and without a live stamp the launcher may
    /// neither be dismissed nor get a line: both would answer an
    /// interaction that is long over.
    fn apply(&self, gadget_id: &GadgetId, stamp: Option<UserStamp>, effects: Vec<Effect>) {
        let now = std::time::Instant::now();
        let stamp = stamp.filter(|stamp| stamp.is_alive(now));
        let mut for_launcher = Vec::new();
        for effect in effects {
            match effect {
                Effect::ReportProblem(text) => report_problem(&self.status, gadget_id, text),
                Effect::ClearProblem => self.status.set_problem(gadget_id, None),
                Effect::RerunQuery => self.refresh.ask(&ResultSource::Gadget {
                    id: gadget_id.clone(),
                }),
                Effect::Dismiss | Effect::ShowMessage(_) if stamp.is_none() => {
                    torchsnap_base::record!(
                        self.console.for_gadget(gadget_id.as_str()),
                        Debug,
                        "gadget.effect";
                        "Dropped the {} effect: its interaction is over (no live stamp)",
                        effect.name()
                    );
                }
                other => for_launcher.push(other),
            }
        }
        if !for_launcher.is_empty() {
            self.services
                .apply_gadget_effects(gadget_id, stamp, for_launcher);
        }
    }

    fn catalog_changed(&self) {
        self.refresh.ask(&ResultSource::Catalog);
    }
}

/// Where a gadget's effects came from. The launcher is open at one of
/// them and not at the other, so the same effect means something else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryPoint {
    /// The user ran an action of a search result.
    Result,
    /// The user pressed a gadget's global shortcut.
    Shortcut,
}

impl EntryPoint {
    fn name(self) -> &'static str {
        match self {
            EntryPoint::Result => "result",
            EntryPoint::Shortcut => "shortcut",
        }
    }
}

/// Hold `effects` against `entry_point` and do what the host does
/// itself. Returns what the launcher still has to act on: for a result
/// action the effects it honours, for a shortcut none, since no launcher
/// is open. The effects that cannot be honoured are dropped with one warn
/// about the gadget for each kind.
///
/// The launcher's footer shows the first `show-message` of a result
/// action as the action's failure, and shows none when the launcher
/// closes or opens a view. Only a message it shows reaches it; the others
/// are dropped with one warn.
fn apply_effects(
    services: &dyn HostServices,
    status: &GadgetStatusStore,
    refresh: &RefreshHub,
    console: &Log,
    gadget_id: &GadgetId,
    entry_point: EntryPoint,
    effects: Vec<Effect>,
) -> Vec<Effect> {
    let mut for_launcher = Vec::new();
    let mut drops: Vec<(&'static str, usize)> = Vec::new();
    let mut message_kept = false;
    let mut unshown_messages = 0usize;
    for effect in effects {
        match (entry_point, effect) {
            (EntryPoint::Result, kept @ (Effect::Dismiss | Effect::OpenView(_))) => {
                for_launcher.push(kept);
            }
            (EntryPoint::Result, kept @ Effect::ShowMessage(_)) if !message_kept => {
                message_kept = true;
                for_launcher.push(kept);
            }
            (EntryPoint::Result, Effect::ShowMessage(_)) => unshown_messages += 1,
            (_, Effect::ReportProblem(text)) => report_problem(status, gadget_id, text),
            (_, Effect::ClearProblem) => status.set_problem(gadget_id, None),
            (_, Effect::RerunQuery) => refresh.ask(&ResultSource::Gadget {
                id: gadget_id.clone(),
            }),
            // Settings sections are keyed by gadget id. Opening Settings
            // hides the launcher.
            (EntryPoint::Result, Effect::OpenSettings) => {
                services.show_settings(Some(gadget_id));
                for_launcher.push(Effect::Dismiss);
            }
            (EntryPoint::Shortcut, Effect::OpenSettings) => {
                services.show_settings(Some(gadget_id));
            }
            (EntryPoint::Shortcut, Effect::OpenView(request)) => {
                services.show_launcher_with_gadget_view(gadget_id, request);
            }
            (_, dropped) => {
                let name = dropped.name();
                match drops.iter_mut().find(|(known, _)| *known == name) {
                    Some((_, count)) => *count += 1,
                    None => drops.push((name, 1)),
                }
            }
        }
    }
    let closes_or_opens_a_view = for_launcher
        .iter()
        .any(|effect| matches!(effect, Effect::Dismiss | Effect::OpenView(_)));
    if message_kept && closes_or_opens_a_view {
        for_launcher.retain(|effect| !matches!(effect, Effect::ShowMessage(_)));
        unshown_messages += 1;
    }
    if unshown_messages == 1 {
        torchsnap_base::record!(
            console.for_gadget(gadget_id.as_str()),
            Warn,
            "gadget.effect",
            effect = "show-message";
            "Dropped the show-message effect of {gadget_id} at a result entry point: the launcher shows only the first message, and none when it closes or opens a view"
        );
    } else if unshown_messages > 1 {
        torchsnap_base::record!(
            console.for_gadget(gadget_id.as_str()),
            Warn,
            "gadget.effect",
            effect = "show-message",
            count = unshown_messages as u64;
            "Dropped {unshown_messages} show-message effects of {gadget_id} at a result entry point: the launcher shows only the first message, and none when it closes or opens a view"
        );
    }
    // One record per kind with its count, so a gadget that answers with
    // thousands of effects does not fill the console.
    for (name, count) in drops {
        if count == 1 {
            torchsnap_base::record!(
                console.for_gadget(gadget_id.as_str()),
                Warn,
                "gadget.effect",
                effect = name;
                "Dropped the {name} effect of {gadget_id} at a {} entry point: it has no meaning there",
                entry_point.name()
            );
        } else {
            torchsnap_base::record!(
                console.for_gadget(gadget_id.as_str()),
                Warn,
                "gadget.effect",
                effect = name,
                count = count as u64;
                "Dropped {count} {name} effects of {gadget_id} at a {} entry point: they have no meaning there",
                entry_point.name()
            );
        }
    }
    for_launcher
}

// =========================================================
// Shortcut Types
// =========================================================

/// What pressing a registered shortcut does.
enum ShortcutTarget {
    /// Toggle the launcher window.
    Launcher,
    /// Route the press back to the gadget that declared the shortcut.
    Gadget {
        gadget_id: GadgetId,
        shortcut_id: String,
        owner: Arc<dyn Gadget>,
    },
}

/// Name Settings gives the launcher shortcut; shown when a gadget
/// shortcut collides with it.
const LAUNCHER_SHORTCUT_LABEL: &str = "Global Shortcut";

// =========================================================
// GadgetSlot — per-gadget state managed by the host
// =========================================================

/// What a slot reports to and writes through on the host that owns it.
#[derive(Clone)]
struct SlotLinks {
    /// What is wrong with each gadget, and the announcement that a gadget
    /// started or stopped.
    status: Arc<GadgetStatusStore>,
    /// The settings the switch of a gadget is written to after repeated
    /// crashes.
    store: Arc<dyn SettingsStore>,
    /// Wakes the host's shortcut reactor after a switch change.
    shortcut_signal: mpsc::Sender<()>,
    /// Where a crash asks the host to start the gadget again.
    restarts: mpsc::UnboundedSender<GadgetId>,
    /// What the crashes of a gadget are counted by.
    clock: Arc<dyn Clock>,
    /// The ids of `gadgets/bundled.toml`, shared with the host.
    bundled_dev_ids: BundledDevIds,
    /// The search on screen, where a gadget that stops takes its inline
    /// view back.
    refresh: Arc<RefreshHub>,
}

/// The ids of `gadgets/bundled.toml` a debug build reads: a development
/// gadget with one of them ships with the app. The loader writes the list
/// once it registered the slots, so the slots share it with the host.
type BundledDevIds = Arc<std::sync::RwLock<Vec<GadgetId>>>;

/// The next place in the order gadgets start in, shared by all slots. Only
/// the order of two values matters, so one counter for the process serves
/// every host.
static NEXT_START: AtomicU64 = AtomicU64::new(1);

/// Wraps a gadget with host-managed lifecycle state. The host owns the
/// enabled flag and the settings dispatcher, so a gadget never manages its
/// own enabled state.
struct GadgetSlot {
    gadget: Arc<dyn Gadget>,

    /// Where this gadget was loaded from. Surfaced to the
    /// Gadgets settings page so it can badge each
    /// entry and gate uninstall to `User` only.
    source_kind: GadgetSourceKind,

    /// Host-owned enabled flag. Checked before including the
    /// gadget in search results, shortcut registration, etc.
    /// Updated by the host when `enabled.<id>` changes in the
    /// settings store. Shared via Arc so `enable()` tasks can
    /// self-disable on failure without blocking the host.
    enabled: Arc<AtomicBool>,

    /// Serializes and deduplicates settings change dispatch for
    /// this gadget. Both `enabled.<id>` changes and
    /// `gadgets.<id>.*` changes queue here, keyed by their kind, and
    /// `submit` drains them all with one handler.
    dispatcher: CoalescingDispatcher<SlotChange>,

    /// What is wrong with each gadget. The slot holds the store so the
    /// handler does not depend on which caller drains the dispatcher.
    status: Arc<GadgetStatusStore>,

    /// Wakes the host's shortcut reactor after a switch change.
    shortcut_signal: mpsc::Sender<()>,

    /// Whether the gadget's `enable()` returned and no `disable()` or crash
    /// followed. `enabled` only says it is meant to run, and is already
    /// set before the first start, so `running` decides whether a start
    /// or a `disable()` is due.
    running: Arc<AtomicBool>,

    /// Set by a crash that asks for a restart: the instance is gone, whatever
    /// `running` says, since a start the crash hit may set it afterwards. A
    /// change of the switch that finds the gadget not running clears it, as
    /// the switch then decides what runs.
    restart_due: Arc<AtomicBool>,

    /// The crashes that count towards turning the gadget off.
    crashes: Arc<CrashLimit>,

    /// Where this gadget stands in the order the running gadgets started
    /// in, 0 while it does not run. Two gadgets that claim the same
    /// prefix: the one that started first keeps it.
    start_order: AtomicU64,

    /// The place a launch reserved for this gadget in slot order, 0 when
    /// none is reserved. `start_order` takes it when the start succeeds,
    /// so the order of the launch does not depend on which `enable()`
    /// returns first.
    launch_rank: AtomicU64,

    /// Held for the whole of every change delivered to the gadget, an
    /// `enable()` included, and by the exit of the app, so a `disable()`
    /// never overlaps an `enable()` and the exit waits for one in flight.
    lifecycle: std::sync::Mutex<()>,

    /// Set once the app exits: changes that arrive from then on are
    /// dropped, and a crash is no longer recorded.
    shutting_down: Arc<AtomicBool>,

    /// Where a panic of the gadget while it handles a setting is
    /// recorded.
    console: Log,

    /// The views of a native gadget that has any, with their lane while
    /// the gadget runs.
    native: Option<torchsnap_gadget_runtime::native_ui::NativeViews>,

    /// How long a switch-off waits for a call of the native views.
    native_views_wait: std::time::Duration,

    /// The ids of `gadgets/bundled.toml`, for [`GadgetSlot::is_bundled`].
    bundled_dev_ids: BundledDevIds,

    /// The search on screen, where the gadget's inline view leaves once it
    /// stops running.
    refresh: Arc<RefreshHub>,
}

impl GadgetSlot {
    fn new(
        gadget: Arc<dyn Gadget>,
        source_kind: GadgetSourceKind,
        links: SlotLinks,
        console: Log,
    ) -> Self {
        let SlotLinks {
            status,
            store,
            shortcut_signal,
            restarts,
            clock,
            bundled_dev_ids,
            refresh,
        } = links;
        let enabled = Arc::new(AtomicBool::new(true));
        let running = Arc::new(AtomicBool::new(false));
        let shutting_down = Arc::new(AtomicBool::new(false));
        let restart_due = Arc::new(AtomicBool::new(false));
        let crashes = Arc::new(CrashLimit::new(clock));
        let host_notes = torchsnap_gadget_services::host_api::gadget_status::HostNotes::new(
            gadget.id(),
            Arc::clone(&status),
            console.for_gadget(gadget.id().as_str()),
        );
        torchsnap_gadget_services::images::image_pool::ImagePool::shared()
            .watch_gadget(host_notes.clone());
        gadget.set_host_notes(host_notes);
        gadget.set_crash_hook(crash_hook(
            gadget.id().clone(),
            CrashHookState {
                enabled: Arc::clone(&enabled),
                running: Arc::clone(&running),
                shutting_down: Arc::clone(&shutting_down),
                restart_due: Arc::clone(&restart_due),
                crashes: Arc::clone(&crashes),
                restarts,
            },
            Arc::clone(&status),
            store,
            shortcut_signal.clone(),
            console.for_gadget(gadget.id().as_str()),
        ));
        let native = gadget.ui().map(|ui| {
            torchsnap_gadget_runtime::native_ui::NativeViews::new(
                ui,
                gadget.id(),
                console.for_gadget(gadget.id().as_str()),
            )
        });
        Self {
            native,
            gadget,
            source_kind,
            enabled,
            dispatcher: CoalescingDispatcher::new(),
            status,
            shortcut_signal,
            running,
            restart_due,
            crashes,
            start_order: AtomicU64::new(0),
            launch_rank: AtomicU64::new(0),
            lifecycle: std::sync::Mutex::new(()),
            shutting_down,
            console,
            native_views_wait: NATIVE_VIEWS_TIMEOUT,
            bundled_dev_ids,
            refresh,
        }
    }

    /// Whether this gadget ships with the app. Decides who keeps a prefix
    /// two gadgets claim and who wins a tie of inline views.
    fn is_bundled(&self) -> bool {
        self.source_kind.ships_with_app(
            self.gadget.id(),
            &self
                .bundled_dev_ids
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// Whether this gadget is currently active. The host owns
    /// this flag — gadgets never manage their own enabled state.
    fn is_active(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Records whether the gadget runs after a change was applied, and
    /// when it started relative to the others. A gadget that keeps running
    /// keeps its place. A gadget that does not run gives up the place a
    /// launch reserved for it, and its inline view leaves the screen: it
    /// was turned off, crashed, or a start that a search reached failed.
    fn note_start(&self) {
        if !self.running.load(Ordering::SeqCst) {
            self.refresh.withdraw(self.gadget.id());
            self.launch_rank.store(0, Ordering::SeqCst);
            if self.start_order.swap(0, Ordering::SeqCst) != 0 {
                self.status.announce();
            }
        } else if self.start_order.load(Ordering::SeqCst) == 0 {
            let reserved = self.launch_rank.swap(0, Ordering::SeqCst);
            let rank = if reserved != 0 {
                reserved
            } else {
                NEXT_START.fetch_add(1, Ordering::SeqCst)
            };
            self.start_order.store(rank, Ordering::SeqCst);
            self.status.announce();
        }
    }

    /// The views the running gadget runs: a native gadget's from its
    /// `ErasedUi`, a WASM gadget's as it described them.
    fn views(&self) -> Arc<[torchsnap_gadget_ui::ViewInfo]> {
        match &self.native {
            Some(native) => native.views(),
            None => self.gadget.views(),
        }
    }

    fn view_sessions(
        &self,
    ) -> Option<Arc<dyn torchsnap_gadget_services::host_api::views::ViewSessions>> {
        match &self.native {
            Some(native) => native.sessions(),
            None => self.gadget.view_sessions(),
        }
    }

    /// A native gadget's views follow whether it runs: their lane is built
    /// once it started and closed before it stops.
    fn follow_native_views(&self) {
        if let Some(native) = &self.native
            && self.running.load(Ordering::SeqCst)
        {
            native.start();
        }
    }

    /// End a native gadget's views before its `disable`, waiting for a
    /// running call until `deadline` at most. `false` when a call of a
    /// view still runs, so the gadget's `disable` must not run beside it.
    fn stop_native_views(&self, deadline: std::time::Instant) -> bool {
        match &self.native {
            Some(native) => native.stop(deadline),
            None => true,
        }
    }

    /// Reserves the next place in the start order for the start a launch
    /// is about to begin.
    fn reserve_launch_rank(&self) {
        self.launch_rank
            .store(NEXT_START.fetch_add(1, Ordering::SeqCst), Ordering::SeqCst);
    }

    /// Start the gadget at launch, if its switch is still on.
    fn start(&self) {
        self.submit(SlotChange::Start, serde_json::Value::Null);
    }

    /// After a start that failed, ask for the shortcuts to be registered
    /// without the gadget.
    fn drop_shortcuts_of_failed_start(&self, failed: bool) {
        if failed {
            torchsnap_base::best_effort::discard(
                self.shortcut_signal.try_send(()),
                "a full or closed channel means the signal is pending or moot",
            );
        }
    }

    /// Cuts the start that runs, unless the queue already holds a newer
    /// switch back on. An off the drain already took is left alone: the
    /// drain applies it itself, and what runs by now may be a start the
    /// user wanted after it.
    fn cut_start_for_pending_off(&self) {
        if self.dispatcher.pending(&SlotChange::Enabled) == Some(serde_json::Value::Bool(false)) {
            self.gadget.abort_start();
        }
    }

    /// Deliver a settings change to this gadget. When another caller
    /// is draining this slot's dispatcher, this returns at once and
    /// that caller applies the change after the ones before it.
    fn submit(&self, change: SlotChange, value: serde_json::Value) {
        // A switch that goes off while `enable()` runs would wait for the
        // lifecycle lock, which the start holds until it ends. Cutting the
        // start lets the lock go sooner. The change is queued first, so a
        // switch back on that follows it coalesces over the off before the
        // decision to cut is taken.
        let switched_off =
            matches!(change, SlotChange::Enabled) && value == serde_json::Value::Bool(false);
        self.dispatcher.enqueue(change, value);
        if switched_off {
            self.cut_start_for_pending_off();
        }

        // A panic is caught per change. Left to unwind, it would keep
        // the dispatcher's drain flag set and silence this gadget for
        // good, and it would kill the settings-dispatch thread.
        self.dispatcher.dispatch(|change, value| {
            // The guard is taken outside the catch below, so a panic of the
            // gadget does not poison the lock; it guards no data, which
            // makes a poisoned lock harmless anyway.
            let _lifecycle = self
                .lifecycle
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if self.shutting_down.load(Ordering::SeqCst) {
                return;
            }
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                torchsnap_base::panics::recovering(|| match change {
                    SlotChange::Enabled => {
                        let new_enabled = value.as_bool().unwrap_or(true);
                        // A user who turns the gadget on again decided to
                        // give it another try.
                        if new_enabled && !self.enabled.load(Ordering::SeqCst) {
                            self.crashes.reset();
                        }
                        // The switch decides what a gadget that does not
                        // run does next.
                        if !self.running.load(Ordering::SeqCst) {
                            self.restart_due.store(false, Ordering::SeqCst);
                        }
                        let deadline = std::time::Instant::now() + self.native_views_wait;
                        if !new_enabled && !self.stop_native_views(deadline) {
                            // A view's call still runs on the gadget: it is
                            // turned off without its `disable`, as a stuck
                            // WASM gadget is.
                            self.running.store(false, Ordering::SeqCst);
                        }
                        apply_enabled_setting(
                            &*self.gadget,
                            &self.enabled,
                            &self.running,
                            &self.status,
                            torchsnap_gadget_services::images::image_pool::ImagePool::shared(),
                            new_enabled,
                        );

                        // The reactor registers the shortcuts of active
                        // gadgets, so it runs once the switch is applied.
                        torchsnap_base::best_effort::discard(
                            self.shortcut_signal.try_send(()),
                            "a full or closed channel means the signal is pending or moot",
                        );
                    }
                    SlotChange::Start => {
                        if self.enabled.load(Ordering::SeqCst)
                            && !self.running.load(Ordering::SeqCst)
                        {
                            let failed = start_gadget(
                                &*self.gadget,
                                &self.enabled,
                                &self.running,
                                &self.status,
                            );
                            self.drop_shortcuts_of_failed_start(failed);
                        }
                    }
                    SlotChange::Restart => {
                        if self.restart_due.swap(false, Ordering::SeqCst)
                            && self.enabled.load(Ordering::SeqCst)
                        {
                            // The inline view and the place in the start
                            // order go first, as for a gadget switched off
                            // and on.
                            self.running.store(false, Ordering::SeqCst);
                            self.note_start();
                            let failed = start_anew(
                                &*self.gadget,
                                &self.enabled,
                                &self.running,
                                &self.status,
                                torchsnap_gadget_services::images::image_pool::ImagePool::shared(),
                            );
                            self.drop_shortcuts_of_failed_start(failed);
                        }
                    }
                    SlotChange::Setting(key) => self.gadget.setting_changed(key, value.clone()),
                })
            }));
            self.follow_native_views();
            self.note_start();
            if let Err(payload) = outcome {
                torchsnap_base::record!(
                    self.console.for_gadget(self.gadget.id().as_str()),
                    Error,
                    "gadget.setting";
                    "The gadget panicked while handling a settings change ({change:?}): {}",
                    torchsnap_base::panics::panic_message(payload.as_ref())
                );
            }
        });
    }
}

/// What of a slot the crash hook reads and sets.
struct CrashHookState {
    enabled: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    shutting_down: Arc<AtomicBool>,
    restart_due: Arc<AtomicBool>,
    crashes: Arc<CrashLimit>,
    restarts: mpsc::UnboundedSender<GadgetId>,
}

/// What the host does when the gadget `id` reports that it crashed and
/// tore itself down. The host asks for the gadget to be started again,
/// as often as [`CrashLimit`] allows, and the gadget stays active
/// meanwhile, so its shortcuts stay registered. After that the gadget is
/// switched off in the stored settings, so it stays off when the app
/// starts again, and the cause is kept for the launcher notice and
/// Settings. The stored switch is the user's choice; this is the one case
/// where the host writes it. Returns whether the gadget was turned off.
///
/// A gadget the user turned off meanwhile is already off: it crashed
/// while being switched off, and nothing is recorded. The echo of the
/// store write comes back through the slot as `Enabled(false)` and finds
/// the gadget off, so it calls no `disable()` on the torn-down instance.
fn crash_hook(
    id: GadgetId,
    state: CrashHookState,
    status: Arc<GadgetStatusStore>,
    store: Arc<dyn SettingsStore>,
    shortcut_signal: mpsc::Sender<()>,
    console: Log,
) -> CrashHook {
    Arc::new(move |cause, op| {
        // The app is exiting: the switch stays as the user left it.
        if state.shutting_down.load(Ordering::SeqCst) {
            return false;
        }
        if !state.enabled.load(Ordering::SeqCst) {
            return false;
        }
        if state.crashes.record_crash() == AfterCrash::Restart {
            state.restart_due.store(true, Ordering::SeqCst);
            state.running.store(false, Ordering::SeqCst);
            // The new instance starts without the problem the old one
            // reported.
            status.set_problem(&id, None);
            // This thread is inside the gadget's call, and a start may
            // wait for the slot's lock, so the host starts it elsewhere.
            torchsnap_base::best_effort::discard(
                state.restarts.send(id.clone()),
                "the receiver goes only with the host",
            );
            return false;
        }

        if state
            .enabled
            .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return false;
        }
        state.running.store(false, Ordering::SeqCst);
        status.crashed(&id, cause);

        // A failed save leaves the switch in memory only, which keeps the
        // gadget off for this run, so it is a warning. The save runs on the
        // thread that saw the crash, once per crash: for a timer tick
        // that is a runtime worker whose guest call blocked it just the
        // same.
        let key = enabled_key(&id);
        store.set(&key, serde_json::Value::Bool(false));
        if let Err(error) = store.save() {
            torchsnap_base::record!(
                console.with_op(op),
                Warn,
                "gadget.crash";
                "The switch of the crashed gadget could not be saved: {}",
                torchsnap_base::error::Chain(&error)
            );
        }
        store.notify(&key);

        // The reactor registered this gadget's shortcuts at startup.
        torchsnap_base::best_effort::discard(
            shortcut_signal.try_send(()),
            "a full or closed channel means the signal is pending or moot",
        );
        true
    })
}

/// What a settings key changes for the gadget it belongs to.
#[derive(Debug, PartialEq, Eq)]
enum SlotChange {
    /// The first start of a gadget whose switch was on at launch.
    Start,
    /// The start of a gadget after a crash, which the crash hook asks for.
    Restart,
    /// The host-managed switch, [`enabled_key`].
    Enabled,
    /// One of the gadget's own settings, by its key relative to
    /// [`gadget_key_prefix`].
    Setting(String),
}

/// The gadget id a settings key belongs to and what it changes there;
/// `None` for keys outside the gadget namespaces and for keys whose id
/// breaks the id rule, which no gadget holds.
fn route_setting_key(key: &str) -> Option<(GadgetId, SlotChange)> {
    let (gadget_id, kind) = parse_gadget_key(key)?;
    let change = match kind {
        GadgetKey::Enabled => SlotChange::Enabled,
        GadgetKey::Setting(name) => SlotChange::Setting(name.to_string()),
    };
    Some((GadgetId::new(gadget_id).ok()?, change))
}

// =========================================================
// GadgetHost
// =========================================================

/// A gadget the loader skipped: its source could not be opened or its
/// bridge could not be built. Such a gadget never reaches `enable()`, so
/// nothing else reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadFailure {
    /// The manifest's gadget name when the manifest was read, else the
    /// name of the file or folder that failed.
    pub name: String,
    /// The archive or folder the gadget came from; none for a gadget
    /// compiled into the binary.
    pub path: Option<std::path::PathBuf>,
    /// What went wrong, with the loader steps and the typed cause kept.
    /// Views word it with [`LoadFailure::reason`].
    pub error: SharedError,
}

impl LoadFailure {
    pub fn new(name: String, path: Option<std::path::PathBuf>, error: anyhow::Error) -> Self {
        Self {
            name,
            path,
            error: SharedError::from(error),
        }
    }

    /// One line on what went wrong. A manifest validation error is
    /// rendered whole, location and cause, from where it sits in the
    /// chain; anything else gives its root cause. The context chain
    /// names loader steps the user cannot act on, and a parser error can
    /// span several lines, so only the first line counts.
    pub fn reason(&self) -> String {
        let error: &(dyn std::error::Error + 'static) = &**self.error;
        // The SDK's test harness words a refused manifest with the same
        // `refusal_line`, so a gadget's test fails with this text.
        if let Some(located) = torchsnap_gadget_runtime::manifest::located(error) {
            return torchsnap_gadget_manifest::chain::refusal_line(located);
        }
        let root = self.error.root_cause().to_string();
        root.lines().next().unwrap_or_default().trim().to_owned()
    }
}

pub struct GadgetHost {
    slots: Vec<GadgetSlot>,
    store: Arc<dyn SettingsStore>,
    frecency: Arc<FrecencyStore>,
    /// The calls into the system: what the capabilities of a gadget use and
    /// where the effects of its actions and shortcuts go.
    services: Arc<dyn HostServices>,
    /// The one watch of the clipboard that the gadgets share.
    clipboard_watch: Arc<ClipboardWatchService>,
    entry_store: EntryStore,

    watched_keys: HashSet<String>,
    shortcut_signal_tx: mpsc::Sender<()>,
    shortcut_signal_rx: std::sync::Mutex<Option<mpsc::Receiver<()>>>,
    /// Where the crash hooks ask for a restart, taken by
    /// [`Self::start_gadgets`].
    restart_tx: mpsc::UnboundedSender<GadgetId>,
    restart_rx: std::sync::Mutex<Option<mpsc::UnboundedReceiver<GadgetId>>>,
    shortcut_problems: ShortcutProblems,
    /// The shortcuts of the last registration the host answered, by
    /// settings key. After a registration the host did not answer, it is
    /// what decides which keys kept their state.
    last_registered: std::sync::Mutex<BTreeMap<String, Shortcut>>,
    /// What is wrong with each gadget, as Settings and the launcher
    /// notice show it.
    status: Arc<GadgetStatusStore>,
    /// The search on screen and when a gadget may refresh its part of it.
    refresh: Arc<RefreshHub>,
    /// Which gadget's inline view the launcher shows.
    inline: std::sync::Mutex<InlineState>,
    /// The serial of the next inline view sent. It only grows, across
    /// searches, so a serial names one showing for the life of the host.
    next_inline_serial: std::sync::atomic::AtomicU64,
    /// Orders the search calls of one generation by when the host made
    /// them, a refresh after the keystroke search it refreshes.
    next_search_sequence: AtomicU64,
    /// What the host tells the user about gadgets it refused something of.
    notes: GadgetNotes,
    /// The ids of `gadgets/bundled.toml` a debug build reads: a development
    /// gadget with one of them counts as bundled.
    bundled_dev_ids: BundledDevIds,
    /// The display names of the gadgets that ship with the app, as the
    /// loader reserved them, also those of a bundled gadget that failed
    /// to load.
    bundled_names: Vec<torchsnap_gadget_services::host_api::gadget_name::ProtectedName>,
    /// The ids of the gadgets the user can't turn off.
    always_on: Vec<GadgetId>,
    load_failures: Vec<LoadFailure>,
    /// Where the host's own records go. Off until the app hands in
    /// the collector's handle with `set_console`.
    console: Log,
}

/// What `register_all_shortcuts` reports to the reactor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Registration {
    /// The host answered, refusals included.
    Answered,
    /// The host could not carry the registration out, so what the OS
    /// holds is unknown.
    Unanswered,
}

/// Registers the shortcuts again each time `signals` carries a change.
/// Changes that arrive while a registration runs coalesce into one more
/// registration.
///
/// A registration may wait for the main thread, so it runs on the
/// blocking pool: a worker of the async runtime stays free for the other
/// tasks. After a registration the host did not answer, one more runs
/// without a signal, since the unanswered one may have been applied
/// after all. That retry is not retried; the next signal starts over.
async fn run_shortcut_reactor(host: Arc<GadgetHost>, mut signals: mpsc::Receiver<()>) {
    let mut retry_pending = false;
    loop {
        if !retry_pending && signals.recv().await.is_none() {
            break;
        }
        // Drain any additional queued signals to coalesce rapid changes
        // into a single re-registration.
        while signals.try_recv().is_ok() {}
        let is_retry = std::mem::take(&mut retry_pending);

        let round_host = Arc::clone(&host);
        let round =
            torchsnap_base::runtime::spawn_blocking(move || round_host.register_all_shortcuts())
                .await;
        match round {
            Ok(Registration::Answered) => {}
            Ok(Registration::Unanswered) => retry_pending = !is_retry,
            Err(error) => torchsnap_base::record!(
                host.console(),
                Warn,
                "shortcuts.register";
                "A shortcut registration failed: {error}"
            ),
        }
    }
}

/// How long a gadget's database migrations may run. A turn-off or a quit
/// cuts them between statements and inside a statement that loops, so this
/// holds nothing the user cannot stop, and a migration that rebuilds a
/// large database gets its time.
pub const MIGRATION_TIMEOUT: std::time::Duration = torchsnap_storage::LONG_SQL_TIMEOUT;

impl GadgetHost {
    pub fn new(
        store: Arc<dyn SettingsStore>,
        frecency: Arc<FrecencyStore>,
        services: Arc<dyn HostServices>,
    ) -> Self {
        let (tx, rx) = mpsc::channel(1);
        let (restart_tx, restart_rx) = mpsc::unbounded_channel();
        Self {
            restart_tx,
            restart_rx: std::sync::Mutex::new(Some(restart_rx)),
            slots: Vec::new(),
            store,
            frecency,
            clipboard_watch: ClipboardWatchService::new(Arc::clone(&services)),
            services,
            entry_store: EntryStore::new(),
            watched_keys: HashSet::new(),
            shortcut_signal_tx: tx,
            shortcut_signal_rx: std::sync::Mutex::new(Some(rx)),
            shortcut_problems: ShortcutProblems::default(),
            last_registered: std::sync::Mutex::default(),
            status: Arc::default(),
            refresh: RefreshHub::new(),
            inline: std::sync::Mutex::default(),
            next_inline_serial: std::sync::atomic::AtomicU64::new(1),
            next_search_sequence: AtomicU64::new(0),
            notes: GadgetNotes::new(Arc::new(
                torchsnap_gadget_runtime::runtime::clock::SystemClock,
            )),
            bundled_dev_ids: BundledDevIds::default(),
            bundled_names: Vec::new(),
            always_on: Vec::new(),
            load_failures: Vec::new(),
            console: Collector::new(false).log(),
        }
    }

    /// The handle of the process's collector the host writes its records
    /// through.
    pub fn console(&self) -> &Log {
        &self.console
    }

    // =========================================================
    // Bundled gadgets
    // =========================================================

    /// The ids of the development gadgets that ship with the app. A gadget
    /// of the development root counts as bundled when its id is listed.
    pub fn set_bundled_dev_ids(&self, ids: Vec<GadgetId>) {
        *self
            .bundled_dev_ids
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = ids;
    }

    /// Keep the display names the loader reserved for the bundled gadgets,
    /// so the install review refuses them too.
    pub fn set_bundled_names(
        &mut self,
        names: Vec<torchsnap_gadget_services::host_api::gadget_name::ProtectedName>,
    ) {
        self.bundled_names = names;
    }

    /// The display names reserved for the bundled gadgets, whether or not
    /// each loaded.
    pub fn bundled_names(
        &self,
    ) -> &[torchsnap_gadget_services::host_api::gadget_name::ProtectedName] {
        &self.bundled_names
    }

    /// Name the gadgets the user can't turn off.
    /// [`Self::initialize_and_start`] switches each one on, also when the
    /// stored switch is off. Repeated crashes still write the switch off.
    pub fn set_always_on(&mut self, ids: Vec<GadgetId>) {
        self.always_on = ids;
    }

    /// Whether the user can't turn the gadget `gadget_id` off.
    pub fn is_always_on(&self, gadget_id: &GadgetId) -> bool {
        self.always_on.contains(gadget_id)
    }

    #[cfg(test)]
    pub fn bundled_dev_ids(&self) -> Vec<GadgetId> {
        self.bundled_dev_ids
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    #[cfg(test)]
    fn set_notes_clock(&mut self, clock: Arc<dyn torchsnap_gadget_runtime::runtime::clock::Clock>) {
        self.notes = GadgetNotes::new(clock);
    }

    /// Whether `gadget_id` ships with the app, as its slot says.
    fn is_bundled(&self, gadget_id: &GadgetId) -> bool {
        self.slots
            .iter()
            .find(|slot| slot.gadget.id() == gadget_id)
            .is_some_and(GadgetSlot::is_bundled)
    }

    // =========================================================
    // Inline views
    // =========================================================

    fn lock_inline(&self) -> std::sync::MutexGuard<'_, InlineState> {
        self.inline
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A new search starts: no gadget has offered an inline view yet.
    fn begin_inline(&self, generation: SearchGeneration) {
        *self.lock_inline() = InlineState {
            generation: Some(generation),
            ..InlineState::default()
        };
    }

    /// Take in what `source`'s answer says about its inline view, and
    /// send the launcher what it needs for it: a note when the view was
    /// refused, and the new winner when the winner changed. `refreshed`
    /// marks an answer to a refresh, whose change of winner the user may
    /// not have expected. Returns whether `sink` was closed.
    ///
    /// The winner goes out while the inline lock is held. A refresh and
    /// the fan-out pick winners one after the other, and their messages
    /// must reach the launcher in that order, or the launcher shows a view
    /// the host no longer holds. The sink is a channel send that does not
    /// wait.
    fn update_inline(
        &self,
        generation: SearchGeneration,
        source: &GadgetId,
        answer: InlineAnswer,
        refreshed: bool,
        sink: &dyn ResultSink,
    ) -> bool {
        let mut closed = false;
        let offer = match answer {
            InlineAnswer::None => None,
            InlineAnswer::Offer(offer) => Some(*offer),
            InlineAnswer::Refused(reason) => {
                if let Some(note) = self.notes.note(source.as_str(), &reason) {
                    closed |= sink
                        .send(SearchMessage::Note {
                            gadget: source.clone(),
                            text: note.text,
                        })
                        .is_err();
                }
                None
            }
        };

        let mut state = self.lock_inline();
        if state.generation != Some(generation) {
            return closed;
        }
        // An answer that was under way when its gadget stopped offers
        // nothing. Read under the inline lock: either the withdrawal of the
        // stopped gadget comes after and takes the offer out, or it came
        // before and the switch reads as off here.
        let offer = offer.filter(|_| self.active_slot(source).is_some());
        state.pool.offer(source, offer);
        let winner = state.pool.winner(|id| self.is_bundled(id)).cloned();
        if winner.as_ref() == state.shown.as_ref().map(|(_, offer)| offer) {
            return closed;
        }
        state.sent = true;
        let message = match winner {
            Some(winner) => {
                let serial = self
                    .next_inline_serial
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.entry_store.insert_inline(
                    generation,
                    &winner.owner,
                    &winner.key,
                    serial,
                    winner.actions.clone(),
                );
                state.shown = Some((serial, winner.clone()));
                SearchMessage::Inline(Some(InlineView {
                    serial,
                    offer: winner,
                    refreshed,
                }))
            }
            None => {
                state.shown = None;
                // A key press on its way for the withdrawn view must find
                // no command to run.
                self.entry_store.clear_inline(generation);
                SearchMessage::Inline(None)
            }
        };
        closed | sink.send(message).is_err()
    }

    /// `gadget_id` stopped running: its offer leaves the search on screen,
    /// and the launcher hears about the winner that follows, as after a
    /// refresh, since no key press changed it.
    pub(crate) fn withdraw_inline(&self, gadget_id: &GadgetId) {
        let Some((generation, sink)) = self.refresh.active() else {
            return;
        };
        if self.update_inline(
            generation,
            gadget_id,
            InlineAnswer::None,
            true,
            sink.as_ref(),
        ) {
            self.refresh.end(&sink);
        }
    }

    /// Where a search call the host makes now for `generation` stands
    /// among its calls, so a gadget skips the older of two that wait for it.
    fn search_order(&self, generation: SearchGeneration) -> SearchOrder {
        SearchOrder {
            generation,
            sequence: self.next_search_sequence.fetch_add(1, Ordering::SeqCst),
        }
    }

    /// The search of `generation` is done: the launcher still waits for
    /// the definitive word on the inline view when nothing was sent. The
    /// word goes out under the inline lock, as in `update_inline`, so a
    /// refresh that picks a winner after it cannot be overtaken by it.
    /// Returns whether `sink` was closed.
    fn finish_inline(&self, generation: SearchGeneration, sink: &dyn ResultSink) -> bool {
        let mut state = self.lock_inline();
        if state.generation != Some(generation) || state.sent {
            return false;
        }
        state.sent = true;
        sink.send(SearchMessage::Inline(None)).is_err()
    }

    /// Write the host's records through `console`, the handle of the
    /// process's collector.
    pub fn set_console(&mut self, console: Log) {
        self.console = console;
    }

    // =========================================================
    // Capability provisioning
    // =========================================================

    /// Build `ProvisionedCaps` from a list of capability requests.
    ///
    /// The host is the single authority: it reads the requests,
    /// constructs each cap from the provisioning context, and
    /// returns the bundle. Gadgets never build their own caps.
    ///
    /// `source_path` is the gadget's archive/source root —
    /// provided for WASM gadgets, `None` for native gadgets
    /// (native gadgets that request `PathResolver` get a
    /// `gadget_archive` pointing to an empty path).
    pub(crate) fn build_provisioned_caps(
        gadget_id: &GadgetId,
        requests: &[torchsnap_gadget_services::caps::CapRequest],
        ctx: &ProvisioningContext,
        services: &Arc<dyn HostServices>,
        clipboard_watch: &Arc<ClipboardWatchService>,
        source_path: Option<&std::path::Path>,
        console: &Log,
    ) -> anyhow::Result<Arc<torchsnap_gadget_services::caps::ProvisionedCaps>> {
        use anyhow::Context;
        use std::path::PathBuf;
        use torchsnap_base::paths::GadgetPaths;
        use torchsnap_base::settings::GadgetSettings;
        use torchsnap_gadget_services::caps::*;
        use torchsnap_gadget_services::host_api::frecency::GadgetFrecency;

        let mut caps = ProvisionedCaps::default();

        // Build GadgetPaths if any request needs path resolution
        // (PathResolver, Filesystem, or Command all require it).
        let needs_paths = requests.iter().any(|r| {
            matches!(
                r,
                CapRequest::PathResolver
                    | CapRequest::Filesystem { .. }
                    | CapRequest::Command { .. }
            )
        });

        let gadget_paths = needs_paths.then(|| GadgetPaths {
            platform: Arc::clone(&ctx.paths),
            gadget_data: gadget_home_dir(&ctx.dirs.app_data_dir, gadget_id),
            gadget_archive: source_path.map(PathBuf::from).unwrap_or_default(),
        });

        for request in requests {
            match request {
                CapRequest::Opener { permissions } => {
                    caps.opener = Some(Arc::new(OpenerCap::from_services(
                        Arc::clone(services),
                        permissions.clone(),
                    )));
                }
                CapRequest::Http { permissions } => {
                    caps.http = Some(Arc::new(HttpCap::from_permissions(permissions)));
                }
                CapRequest::Filesystem { permissions } => {
                    let paths = gadget_paths
                        .as_ref()
                        .expect("GadgetPaths built when Filesystem requested");
                    let fs_cap = FilesystemCap::new(&permissions.read, paths, &ctx.dirs.own_dirs())
                        .context("compile filesystem patterns")?;
                    let fs_cap = if permissions.pick {
                        fs_cap.with_file_picker(Arc::clone(services))
                    } else {
                        fs_cap
                    };
                    caps.filesystem = Some(Arc::new(fs_cap));
                }
                CapRequest::Command { permissions } => {
                    let paths = gadget_paths
                        .as_ref()
                        .expect("GadgetPaths built when Command requested");
                    let own_dirs = ctx.dirs.own_dirs();
                    let cmd_cap =
                        CommandCap::new(permissions, paths, &own_dirs, ctx.command_profile.clone())
                            .context("compile command rules")?
                            .with_console(console.for_gadget(gadget_id.as_str()));
                    caps.command = Some(Arc::new(cmd_cap));
                }
                CapRequest::SqlStorage { config } => {
                    let db_path = gadget_database_path(&ctx.dirs.app_data_dir, gadget_id);
                    // The database is opened, and migrated, by each
                    // instance as the gadget starts, not here: provisioning
                    // runs for every installed gadget while the app starts,
                    // whether the gadget is on or off.
                    caps.sql_storage = Some(Arc::new(
                        SqlStorageCap::new(db_path, config.migrations.clone(), ctx.migration_limit)
                            .with_database_bound(config.max_bytes),
                    ));
                }
                CapRequest::Clipboard => {
                    let services = Arc::clone(services);
                    caps.clipboard = Some(Arc::new(ClipboardCap::new(Box::new(
                        move |contents, marks| services.write_clipboard(contents, marks),
                    ))));
                }
                CapRequest::ClipboardWatch => {
                    caps.clipboard_watch = Some(Arc::new(ClipboardWatchCap::new(
                        Arc::clone(clipboard_watch),
                        gadget_id.clone(),
                    )));
                }
                CapRequest::WebsiteMetadata => {
                    caps.website_metadata = Some(Arc::new(WebsiteMetadataCap::new(Arc::clone(
                        &ctx.metadata_service,
                    ))));
                }
                CapRequest::IconCache => {
                    caps.icon_cache = Some(Arc::clone(&ctx.icon_cache));
                }
                CapRequest::Settings => {
                    caps.settings = Some(Arc::new(GadgetSettings::new(
                        Arc::clone(&ctx.store),
                        gadget_id,
                    )));
                }
                CapRequest::Frecency => {
                    caps.frecency = Some(Arc::new(GadgetFrecency::new(
                        Arc::clone(&ctx.frecency),
                        gadget_id,
                    )));
                }
                CapRequest::AppCommands { permissions } => {
                    caps.app_commands = Some(Arc::new(AppCommandsCap::new(
                        Arc::clone(services),
                        permissions.clone(),
                    )));
                }
                CapRequest::DarkMode => {
                    caps.dark_mode = Some(Arc::new(DarkModeCap::new(Arc::clone(services))));
                }
                CapRequest::Launchables { permissions } => {
                    caps.launchables = Some(Arc::new(LaunchablesCap::new(
                        Arc::clone(services),
                        permissions.clone(),
                    )));
                }
                CapRequest::SystemActions { permissions } => {
                    caps.system_actions = Some(Arc::new(SystemActionsCap::new(
                        Arc::clone(services),
                        permissions.clone(),
                    )));
                }
                CapRequest::PathResolver => {
                    let paths = gadget_paths
                        .clone()
                        .expect("GadgetPaths built when PathResolver requested");
                    caps.path_resolver = Some(Arc::new(PathResolverCap::new(Arc::new(paths))));
                }
            }
        }

        Ok(Arc::new(caps))
    }

    /// Register a gadget via the factory pattern. The host builds
    /// `ProvisionedCaps` from the declared `requests`, then calls
    /// the `factory` closure with the caps to construct the gadget.
    /// The gadget receives caps as a plain field at construction.
    /// A failing factory registers nothing and returns its error.
    ///
    /// `source_path` is the gadget's archive/source root (for WASM
    /// gadgets); `None` for native gadgets.
    pub fn register_with_caps<G, F>(
        &mut self,
        gadget_id: &GadgetId,
        requests: Vec<torchsnap_gadget_services::caps::CapRequest>,
        ctx: &ProvisioningContext,
        source_path: Option<&std::path::Path>,
        factory: F,
        source_kind: GadgetSourceKind,
    ) -> anyhow::Result<()>
    where
        G: Gadget + 'static,
        F: FnOnce(Arc<torchsnap_gadget_services::caps::ProvisionedCaps>) -> anyhow::Result<G>,
    {
        let caps = Self::build_provisioned_caps(
            gadget_id,
            &requests,
            ctx,
            &self.services,
            &self.clipboard_watch,
            source_path,
            &self.console,
        )
        .with_context(|| format!("provision the capabilities of `{gadget_id}`"))?;
        self.slots.push(
            build_slot(
                caps,
                factory,
                source_kind,
                self.slot_links(),
                self.console.clone(),
            )
            .with_context(|| format!("build the slot of `{gadget_id}`"))?,
        );
        Ok(())
    }

    /// Snapshot of the gadget-id → source-kind mapping. Exposed
    /// to the Gadgets settings page. The host's slot
    /// list is append-only after setup, so this snapshot is
    /// stable over the process lifetime.
    pub fn gadget_sources(&self) -> std::collections::HashMap<GadgetId, GadgetSourceKind> {
        self.slots
            .iter()
            .map(|slot| (slot.gadget.id().clone(), slot.source_kind))
            .collect()
    }

    /// The settings page of every gadget that declares one (ADR 15), by
    /// gadget id. Stable for the process, like `gadget_sources`.
    pub fn settings_pages(
        &self,
    ) -> std::collections::HashMap<GadgetId, torchsnap_base::settings::page::SettingsPage> {
        settings_pages_of(&self.slots)
    }

    // =========================================================
    // Initialization
    // =========================================================

    /// Write the settings defaults, read each gadget's switch and
    /// register the shortcuts. [`Self::start_gadgets`] starts the gadgets
    /// and [`Self::start_shortcut_reactor`] spawns the reactor, once the
    /// host is in its `Arc`.
    ///
    /// Must be called exactly once after all gadgets are registered
    /// and before the host goes into its `Arc`.
    pub fn initialize_and_start(&mut self) {
        // -------------------------------------------------------
        // Phase 1: Initialize gadget settings defaults (synchronous)
        // -------------------------------------------------------
        for slot in &self.slots {
            let id = slot.gadget.id();
            let prefix = gadget_key_prefix(id);
            let current = SettingsInit::from_store(&self.store, &prefix);
            let initialized = slot.gadget.initialize_settings(current);
            initialized.apply(&self.store, &prefix);

            let sink: Arc<dyn GadgetEffectSink> = Arc::new(ServicesSink {
                services: Arc::clone(&self.services),
                status: Arc::clone(&self.status),
                refresh: Arc::clone(&self.refresh),
                console: self.console.clone(),
            });
            if let Some(native) = &slot.native {
                native.set_sink(Arc::clone(&sink));
                native.set_link_opener(Arc::clone(&self.services));
            }
            slot.gadget.set_effect_sink(sink);

            // The host-managed switch is on where no value exists, and
            // for a gadget the user can't turn off, also after a crash
            // wrote it off.
            let switch = enabled_key(id);
            if self.is_always_on(id) || self.store.get(&switch).is_none() {
                self.store.set(&switch, serde_json::Value::Bool(true));
            }

            // Read the current enabled state and apply to the slot.
            let enabled = self
                .store
                .get(&switch)
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            slot.enabled.store(enabled, Ordering::Relaxed);
        }

        // -------------------------------------------------------
        // Collect watched keys for reactive re-registration
        // -------------------------------------------------------
        self.watched_keys.insert(GlobalShortcut::KEY.to_string());

        let mut keys_to_watch = Vec::new();
        for slot in &self.slots {
            let id = slot.gadget.id();

            // Watch the host-managed enabled key for shortcut reactor.
            keys_to_watch.push(enabled_key(id));

            // Watch shortcut keys so the reactor re-registers when
            // a user changes a shortcut binding.
            for s in slot.gadget.shortcuts() {
                keys_to_watch.push(gadget_setting_key(id, &s.settings_key));
            }
        }
        self.watched_keys.extend(keys_to_watch);

        // -------------------------------------------------------
        // Register initial shortcuts
        // -------------------------------------------------------
        self.register_all_shortcuts();
    }

    /// The search that owns `sink` is over: its handle was dropped. A
    /// gadget's refresh no longer reaches the sink.
    pub fn end_search(&self, sink: &Arc<dyn ResultSink>) {
        self.refresh.end(sink);
    }

    /// Asks `source` again for the search on screen and sends the answer
    /// as `Refreshed`. Dropped when the source was not asked in that
    /// search, its gadget is off, or the search has moved on.
    pub(crate) async fn refresh_run(&self, source: &ResultSource) {
        match source {
            ResultSource::Gadget { id } => self.refresh_gadget(id).await,
            ResultSource::Catalog => self.refresh_catalogs().await,
        }
    }

    /// The catalogs of all gadgets again, as one batch.
    async fn refresh_catalogs(&self) {
        // No record when the search on screen matched no catalog: a
        // gadget publishes whenever its list changes, mostly with the
        // launcher closed.
        let Some((search, searched)) = self.refresh.ticket(&ResultSource::Catalog) else {
            return;
        };
        let generation = search.generation;
        if !self.entry_store.is_current(generation) {
            return;
        }
        let entries = Arc::new(self.match_catalogs(&searched.query).await);

        // The match took its time: the user may have typed on.
        if !self.entry_store.is_current(generation) {
            return;
        }
        self.entry_store
            .insert(generation, ResultSource::Catalog, Arc::clone(&entries));
        if search
            .sink
            .send(SearchMessage::Refreshed {
                source: ResultSource::Catalog,
                entries,
            })
            .is_err()
        {
            self.refresh.end(&search.sink);
        }
    }

    /// The catalog rows of the running gadgets for `query`, matched on the
    /// blocking pool.
    async fn match_catalogs(&self, query: &str) -> Hits {
        let gadgets: Vec<Arc<dyn Gadget>> = self
            .slots
            .iter()
            .filter(|s| s.is_active())
            .map(|s| Arc::clone(&s.gadget))
            .collect();
        let frecency = self.frecency.clone();
        let query = query.to_owned();
        let console = self.console.clone();
        torchsnap_base::runtime::spawn_blocking(move || {
            Self::search_catalogs_static(&console, &gadgets, &frecency, &query)
        })
        .await
        .expect("the catalog search task catches each gadget's panic")
    }

    /// Runs the search of `gadget_id` again.
    async fn refresh_gadget(&self, gadget_id: &GadgetId) {
        let source = ResultSource::Gadget {
            id: gadget_id.clone(),
        };
        let Some((search, searched)) = self.refresh.ticket(&source) else {
            torchsnap_base::record!(
                self.console.for_gadget(gadget_id.as_str()),
                Debug,
                "gadget.search";
                "Dropped a refresh of {gadget_id}: the search on screen did not ask it"
            );
            return;
        };
        let generation = search.generation;
        if !self.entry_store.is_current(generation) {
            return;
        }
        let Some(gadget) = self
            .active_slot(gadget_id)
            .map(|slot| Arc::clone(&slot.gadget))
        else {
            return;
        };

        let row_order = if searched.prefix.is_some() {
            RowOrder::OfTheGadget
        } else {
            RowOrder::Merged
        };
        let Searched { query, prefix } = searched;
        let order = self.search_order(generation);
        let console = self.console.clone();
        let asked = gadget_id.clone();
        let response = torchsnap_base::runtime::spawn_blocking(move || {
            call_in_search(&console, &asked, "search", || {
                gadget.search(&query, prefix.as_deref(), order)
            })
        })
        .await
        .expect("the refresh task catches the gadget's panic")
        .flatten();

        // The gadget took its time: the user may have typed on.
        if !self.entry_store.is_current(generation) {
            return;
        }
        let Some(mut response) = response else {
            return;
        };
        let inline = take_inline(&mut response);
        let mut closed = false;

        if sends_a_batch(&response) {
            let entries = self.ranked_rows(generation, gadget_id, response, row_order);
            closed |= search
                .sink
                .send(SearchMessage::Refreshed { source, entries })
                .is_err();
        }
        closed |= self.update_inline(generation, gadget_id, inline, true, search.sink.as_ref());
        if closed {
            self.refresh.end(&search.sink);
        }
    }

    /// The prefixes the gadget `id` claims while it runs, each with the
    /// gadget that owns it instead when this one lost it. Read by the
    /// Settings gadget pages.
    pub fn prefixes(&self, id: &GadgetId) -> Vec<PrefixClaim> {
        prefix_claims(&self.slots, id)
    }

    /// What is wrong with each gadget, now and after every change, for
    /// the Settings gadget pages and the launcher notice. A gadget with
    /// nothing to say has no record. The subscribers are also woken when a
    /// gadget starts or stops, which decides who owns a prefix.
    pub fn status(&self) -> watch::Receiver<BTreeMap<GadgetId, GadgetStatus>> {
        self.status.subscribe()
    }

    /// Start the gadgets whose switch is on, in parallel and in the
    /// background. Call once after `initialize_and_start`, when the host
    /// is in its `Arc`.
    ///
    /// Each gadget's `enable()` runs on a blocking thread, as a change
    /// delivered through the gadget's slot: a switch-off that arrives while
    /// it runs waits for it, and the exit of the app does too. On failure
    /// the shared `enabled` flag is set to false so the host stops
    /// dispatching to the gadget, and the error is kept for Settings. The
    /// shortcuts registered by `initialize_and_start` still include a
    /// gadget that failed, so a failure asks the reactor to register them
    /// again without it.
    pub fn start_gadgets(self: &Arc<Self>) {
        self.refresh.bind(Arc::downgrade(self));
        self.listen_for_restarts();
        let runtime = torchsnap_base::runtime::handle();
        // The starts run in parallel and end in any order, so the places
        // are handed out here, in the order the loader listed the gadgets:
        // of two gadgets that claim one prefix, the earlier slot owns it.
        for slot in &self.slots {
            if slot.enabled.load(Ordering::Relaxed) {
                slot.reserve_launch_rank();
            }
        }
        for index in 0..self.slots.len() {
            if !self.slots[index].enabled.load(Ordering::Relaxed) {
                continue;
            }
            let host = Arc::clone(self);
            runtime.spawn_blocking(move || host.slots[index].start());
        }
    }

    /// Starts each gadget a crash hook asks for, on a blocking thread as
    /// at launch. A crash before this call waits in the channel.
    fn listen_for_restarts(self: &Arc<Self>) {
        let mut restarts = self
            .restart_rx
            .lock()
            .expect("restart_rx not poisoned")
            .take()
            .expect("start_gadgets called exactly once");
        let host = Arc::downgrade(self);
        torchsnap_base::runtime::spawn(async move {
            while let Some(id) = restarts.recv().await {
                let Some(host) = host.upgrade() else {
                    break;
                };
                torchsnap_base::runtime::spawn_blocking(move || {
                    if let Some(slot) = host.slots.iter().find(|slot| *slot.gadget.id() == id) {
                        slot.submit(SlotChange::Restart, serde_json::Value::Null);
                    }
                });
            }
        });
    }

    /// Spawn the shortcut reactor task. Called once after the host
    /// is wrapped in `Arc`, so we can
    /// pass `Arc<GadgetHost>` into the async task.
    pub fn start_shortcut_reactor(self: &Arc<Self>) {
        let rx = self
            .shortcut_signal_rx
            .lock()
            .expect("shortcut_signal_rx not poisoned")
            .take()
            .expect("start_shortcut_reactor called exactly once");

        torchsnap_base::runtime::spawn(run_shortcut_reactor(Arc::clone(self), rx));
    }

    /// Check whether a settings key change should trigger shortcut
    /// re-registration.
    pub fn is_key_watched(&self, key: &str) -> bool {
        self.watched_keys.contains(key)
    }

    /// Signal the reactor to re-register shortcuts. Non-blocking;
    /// drops the signal if the channel is full (coalescing).
    pub fn notify_shortcut_change(&self) {
        torchsnap_base::best_effort::discard(
            self.shortcut_signal_tx.try_send(()),
            "a full or closed channel means the signal is pending or moot",
        );
    }

    // =========================================================
    // Shortcut Registration
    // =========================================================

    /// Why shortcuts from the latest registration are not active, keyed
    /// by settings key, now and whenever that changes. Read by the Settings
    /// shortcut rows.
    pub fn shortcut_problem_changes(&self) -> watch::Receiver<BTreeMap<String, ShortcutProblem>> {
        self.shortcut_problems.subscribe()
    }

    /// Why shortcuts from the latest registration are not active,
    /// keyed by settings key.
    pub fn shortcut_problems(&self) -> std::collections::BTreeMap<String, ShortcutProblem> {
        self.shortcut_problems.snapshot()
    }

    /// Remember a gadget the loader skipped. The loader runs before the
    /// host is shared, so the list is final once the host starts.
    pub fn record_load_failure(&mut self, failure: LoadFailure) {
        self.load_failures.push(failure);
    }

    /// The gadgets the loader skipped, in scan order.
    pub fn load_failures(&self) -> &[LoadFailure] {
        &self.load_failures
    }

    fn slot_links(&self) -> SlotLinks {
        SlotLinks {
            status: Arc::clone(&self.status),
            store: Arc::clone(&self.store),
            shortcut_signal: self.shortcut_signal_tx.clone(),
            restarts: self.restart_tx.clone(),
            clock: Arc::new(SystemClock),
            bundled_dev_ids: Arc::clone(&self.bundled_dev_ids),
            refresh: Arc::clone(&self.refresh),
        }
    }

    /// Start a gadget that failed to start again, the way switching it
    /// on does (`retry_with`). Blocks while `enable()` runs, unless
    /// another change to the gadget is being delivered: then it returns
    /// at once, and that delivery starts the gadget once it is done.
    pub fn retry_enable(&self, gadget_id: &GadgetId) -> anyhow::Result<()> {
        if !self.slots.iter().any(|s| s.gadget.id() == gadget_id) {
            anyhow::bail!("unknown gadget source: {gadget_id}");
        }
        let key = enabled_key(gadget_id);
        retry_with(
            || self.store.get(&key),
            |on| self.handle_setting_changed(&key, serde_json::Value::Bool(on)),
        )
    }

    fn register_all_shortcuts(&self) -> Registration {
        // Plan before unregistering: a missing, invalid or duplicate
        // combo is found here and costs only its own shortcut.
        let ShortcutPlan {
            accepted,
            mut problems,
        } = plan_shortcuts(self.shortcut_requests());

        let requested: BTreeMap<String, Shortcut> = accepted
            .iter()
            .map(|(shortcut, request)| (request.settings_key.clone(), *shortcut))
            .collect();
        let registrations = accepted
            .into_iter()
            .map(|(shortcut, request)| {
                let ShortcutRequest {
                    settings_key,
                    target,
                    ..
                } = request;
                let press_services = Arc::clone(&self.services);
                let press_console = self.console.clone();
                let press_status = Arc::clone(&self.status);
                let press_refresh = Arc::clone(&self.refresh);
                ShortcutRegistration {
                    settings_key,
                    shortcut,
                    on_press: Arc::new(move || {
                        dispatch_shortcut(
                            &*press_services,
                            &press_status,
                            &press_refresh,
                            &press_console,
                            &target,
                        )
                    }),
                }
            })
            .collect();

        let outcome = match self.services.register_shortcuts(registrations) {
            Ok(refused) => {
                for (settings_key, error) in refused {
                    problems.insert(settings_key, ShortcutProblem::Rejected { error });
                }
                *self
                    .last_registered
                    .lock()
                    .expect("last_registered lock is never poisoned") = requested;
                Registration::Answered
            }
            Err(error) => {
                // Settings shows the cause the host reported, without the
                // step around it.
                let error = SharedError::from(anyhow::Error::from_boxed(error.into_cause()));
                torchsnap_base::record!(
                    self.console,
                    Warn,
                    "shortcuts.register";
                    "Shortcuts not registered: {error}"
                );
                self.keep_unchanged_shortcut_problems(requested, &error, &mut problems);
                Registration::Unanswered
            }
        };

        for (settings_key, problem) in &problems {
            torchsnap_base::record!(
                self.console,
                Warn,
                "shortcuts.register",
                key = settings_key;
                "Shortcut {settings_key} is not registered: {problem:?}"
            );
        }
        self.shortcut_problems.replace(problems);
        outcome
    }

    /// After a registration the host did not answer, the OS may hold the
    /// shortcuts of the last answered one or the new ones. A key whose
    /// shortcut did not change since the last answered registration keeps
    /// the state it had. A new or changed key shows `error`, since it may
    /// not be registered.
    fn keep_unchanged_shortcut_problems(
        &self,
        requested: BTreeMap<String, Shortcut>,
        error: &SharedError,
        problems: &mut BTreeMap<String, ShortcutProblem>,
    ) {
        let previous = self.shortcut_problems.snapshot();
        let last_registered = self
            .last_registered
            .lock()
            .expect("last_registered lock is never poisoned");
        for (settings_key, shortcut) in requested {
            if last_registered.get(&settings_key) == Some(&shortcut) {
                if let Some(problem) = previous.get(&settings_key) {
                    problems.insert(settings_key, problem.clone());
                }
            } else {
                problems.insert(
                    settings_key,
                    ShortcutProblem::Rejected {
                        error: error.clone(),
                    },
                );
            }
        }
    }

    /// Every shortcut to register, in the order that decides
    /// collisions: the launcher first, then active gadgets in their
    /// registration order. A gadget shortcut without a stored combo
    /// uses its declared default; the launcher has none, since the
    /// settings defaults always store one.
    fn shortcut_requests(&self) -> Vec<ShortcutRequest<ShortcutTarget>> {
        let mut requests = vec![ShortcutRequest {
            settings_key: GlobalShortcut::KEY.to_string(),
            label: LAUNCHER_SHORTCUT_LABEL.to_string(),
            combo: self.stored_combo(GlobalShortcut::KEY),
            target: ShortcutTarget::Launcher,
        }];

        for slot in self.slots.iter().filter(|slot| slot.is_active()) {
            let gadget_id = slot.gadget.id().clone();
            for decl in slot.gadget.shortcuts() {
                let settings_key = gadget_setting_key(&gadget_id, &decl.settings_key);
                let combo = self
                    .stored_combo(&settings_key)
                    .unwrap_or_else(|| decl.default_shortcut.clone());
                requests.push(ShortcutRequest {
                    settings_key,
                    label: decl.label.clone(),
                    combo: Some(combo),
                    target: ShortcutTarget::Gadget {
                        gadget_id: gadget_id.clone(),
                        shortcut_id: decl.id,
                        owner: Arc::clone(&slot.gadget),
                    },
                });
            }
        }

        requests
    }

    /// Does what a press of the shortcut `shortcut_id` of `gadget_id`
    /// does, for a user who triggers it by name instead of by a registered
    /// key. The names come from the user: one that no active gadget has
    /// writes a console line and nothing else happens.
    pub fn trigger_shortcut(&self, gadget_id: &str, shortcut_id: &str) {
        let declaring = self
            .slots
            .iter()
            .filter(|slot| slot.is_active() && slot.gadget.id().as_str() == gadget_id)
            .find(|slot| {
                let declared = slot.gadget.shortcuts();
                declared.iter().any(|shortcut| shortcut.id == shortcut_id)
            });
        let Some(slot) = declaring else {
            torchsnap_base::record!(
                self.console,
                Warn,
                "shortcuts.trigger";
                "Nothing to trigger: no active gadget \"{gadget_id}\" has a shortcut \"{shortcut_id}\""
            );
            return;
        };
        dispatch_shortcut(
            &*self.services,
            &self.status,
            &self.refresh,
            &self.console,
            &ShortcutTarget::Gadget {
                gadget_id: slot.gadget.id().clone(),
                shortcut_id: shortcut_id.to_owned(),
                owner: Arc::clone(&slot.gadget),
            },
        );
    }

    /// The combo stored under `settings_key`, if it holds a string.
    fn stored_combo(&self, settings_key: &str) -> Option<String> {
        self.store
            .get(settings_key)
            .and_then(|v| v.as_str().map(String::from))
    }

    // =========================================================
    // Search
    // =========================================================

    /// Search all gadgets against the given query, streaming
    /// results to the launcher as they become available.
    ///
    /// Catalog results are sent first (sync, fast). Query gadgets
    /// are dispatched concurrently on the blocking thread pool and
    /// their results stream to the launcher as each gadget
    /// completes.
    pub async fn search(&self, query: &str, sink: Arc<dyn ResultSink>) {
        // Entries of an older, still-running search arrive tagged
        // with its generation and are dropped by the store.
        let generation = self.entry_store.begin_search();
        self.begin_inline(generation);
        self.refresh.begin(generation, Arc::clone(&sink));
        let on_results: &dyn ResultSink = &*sink;

        if query.is_empty() {
            torchsnap_base::best_effort::discard(
                on_results.send(SearchMessage::Done),
                "the receiver may be gone",
            );
            return;
        }

        // =======================================================
        // Prefix routing: longest match wins. Exclusive — only
        // the matched gadget runs, no catalogs, no fan-out.
        // =======================================================

        // A query behind a view prefix belongs to the view the launcher
        // shows; no gadget searches it.
        if matches!(route_of(&self.slots, query), Route::View { .. }) {
            torchsnap_base::best_effort::discard(
                on_results.send(SearchMessage::Done),
                "the receiver may be gone",
            );
            return;
        }

        if let Some((gadget, prefix)) = find_prefix_match(&self.slots, query) {
            // Note: prefix match already checked is_active() internally
            let stripped = query[prefix.len()..].to_string();
            let source = gadget.id().clone();
            let prefix_owned = prefix;
            let gadget = Arc::clone(gadget);

            let prefix_for_search = prefix_owned.clone();
            // Held until the search sent `Done`: the gadget's answer is the
            // whole search, so a refresh of it comes after the search ends
            // and cannot overtake its batch or its end.
            let result_source = ResultSource::Gadget { id: source.clone() };
            let keystroke = self.refresh.keystroke(&result_source);
            let searched_text = stripped.clone();
            let order = self.search_order(generation);
            let console = self.console.clone();
            let searched_gadget = source.clone();
            let response = torchsnap_base::runtime::spawn_blocking(move || {
                call_in_search(&console, &searched_gadget, "search", || {
                    gadget.search(&stripped, Some(&prefix_for_search), order)
                })
            })
            .await
            .expect("the prefix search task catches the gadget's panic")
            .flatten();

            let mut inline = InlineAnswer::None;
            let entries = match response {
                Some(mut response) => {
                    inline = take_inline(&mut response);
                    self.ranked_rows(generation, &source, response, RowOrder::OfTheGadget)
                }
                None => Arc::new(Hits::answered(Vec::new())),
            };

            torchsnap_base::best_effort::discard(
                on_results.send(SearchMessage::SearchResults {
                    source: result_source.clone(),
                    entries,
                }),
                "the receiver may be gone",
            );
            // A closed sink means the receiver is gone; the search ends
            // with this answer anyway.
            self.update_inline(generation, &source, inline, false, on_results);
            self.refresh.record(
                generation,
                &result_source,
                &searched_text,
                Some(&prefix_owned),
            );
            self.finish_inline(generation, on_results);
            torchsnap_base::best_effort::discard(
                on_results.send(SearchMessage::Done),
                "the receiver may be gone",
            );
            drop(keystroke);
            return;
        }

        // =======================================================
        // No prefix: catalog search + concurrent query gadgets.
        // =======================================================

        // Phase 1: catalog search (sync, CPU-bound). Send results
        // to the launcher immediately.
        //
        // Held until the batch is sent: a catalog that changes meanwhile is
        // matched again after it, and not dropped for want of a record.
        let keystroke = self.refresh.keystroke(&ResultSource::Catalog);
        let catalog_results = Arc::new(self.match_catalogs(query).await);

        // Always emit — the launcher uses the catalog batch as
        // the canonical "new generation, recompute" signal, so
        // an empty catalog must still cross the wire.
        self.entry_store.insert(
            generation,
            ResultSource::Catalog,
            Arc::clone(&catalog_results),
        );
        torchsnap_base::best_effort::discard(
            on_results.send(SearchMessage::SearchResults {
                source: ResultSource::Catalog,
                entries: catalog_results,
            }),
            "the receiver may be gone",
        );
        self.refresh
            .record(generation, &ResultSource::Catalog, query, None);
        drop(keystroke);

        // Phase 2: query gadgets — spawn concurrently, deliver
        // results to the frontend as each gadget completes.
        let mut join_set = JoinSet::new();
        // Each gadget is held out of refreshing until its batch is sent.
        let mut keystrokes = HashMap::new();
        // Only these gadgets can offer an inline view, so the launcher
        // hears that none comes once they answered, not once the slowest
        // gadget did.
        let mut inline_pending = 0usize;

        for slot in &self.slots {
            // A gadget that answers only through its prefixes and views
            // takes no part in the search without a prefix: it gets no
            // call, and nothing waits for it.
            if !slot.is_active() || !slot.gadget.answers_root_query() {
                continue;
            }

            let source = slot.gadget.id().clone();
            let result_source = ResultSource::Gadget { id: source.clone() };
            keystrokes.insert(source.clone(), self.refresh.keystroke(&result_source));
            let gadget = Arc::clone(&slot.gadget);
            let query = query.to_string();
            let may_offer = gadget.may_offer_inline();
            inline_pending += usize::from(may_offer);

            let order = self.search_order(generation);
            let console = self.console.clone();
            join_set.spawn_blocking(move || {
                let response = call_in_search(&console, &source, "search", || {
                    gadget.search(&query, None, order)
                })
                .flatten();
                (source, may_offer, response)
            });
        }
        if inline_pending == 0 {
            self.finish_inline(generation, on_results);
        }

        // Drain the JoinSet — each completed task yields one
        // gadget's results, preserving incremental delivery.
        while let Some(result) = join_set.join_next().await {
            let (source, may_offer, response) =
                result.expect("a query search task catches the gadget's panic");
            // Recorded whatever it answered: a gadget that skipped the search
            // (busy or starting) answers nothing and asks for this search
            // again once it can answer.
            let result_source = ResultSource::Gadget { id: source.clone() };
            self.refresh.record(generation, &result_source, query, None);

            let Some(mut response) = response else {
                keystrokes.remove(&source);
                if may_offer {
                    self.inline_answered(&mut inline_pending, generation, on_results);
                }
                continue;
            };
            let inline = take_inline(&mut response);

            // A gadget with no rows tree takes no part in the list: no
            // batch, so nothing it sent before is evicted or replaced.
            if sends_a_batch(&response) {
                let entries = self.ranked_rows(generation, &source, response, RowOrder::Merged);

                // Always emit; a gadget going from results to empty
                // relies on this message to evict its prior entries.
                torchsnap_base::best_effort::discard(
                    on_results.send(SearchMessage::SearchResults {
                        source: ResultSource::Gadget { id: source.clone() },
                        entries,
                    }),
                    "the receiver may be gone",
                );
            }
            // The receiver may be gone; the other gadgets' answers are
            // drained all the same.
            self.update_inline(generation, &source, inline, false, on_results);
            if may_offer {
                self.inline_answered(&mut inline_pending, generation, on_results);
            }
            keystrokes.remove(&source);
        }

        self.finish_inline(generation, on_results);
        torchsnap_base::best_effort::discard(
            on_results.send(SearchMessage::Done),
            "the receiver may be gone",
        );
    }

    /// One more gadget of the fan-out that may offer an inline view
    /// answered. After the last of them, the launcher gets the definitive
    /// word on the inline view, if no other message gave it yet.
    fn inline_answered(
        &self,
        pending: &mut usize,
        generation: SearchGeneration,
        sink: &dyn ResultSink,
    ) {
        *pending -= 1;
        if *pending == 0 {
            self.finish_inline(generation, sink);
        }
    }

    /// The rows of one gadget's answer: checked, named after the gadget,
    /// scored with frecency, sorted and kept for a later action.
    fn ranked_rows(
        &self,
        generation: SearchGeneration,
        source: &GadgetId,
        response: GadgetResponse,
        order: RowOrder,
    ) -> Arc<Hits> {
        let mut entries = process_gadget_response(response, source);
        self.frecency.apply_scores(source, &mut entries);
        match order {
            RowOrder::OfTheGadget => {
                entries.sort_by_key(|entry| std::cmp::Reverse(entry.inner.score));
            }
            RowOrder::Merged => entries.sort_by(|a, b| a.cmp_sort_key(b)),
        }
        let hits = Arc::new(Hits::answered(entries));
        self.entry_store.insert(
            generation,
            ResultSource::Gadget { id: source.clone() },
            Arc::clone(&hits),
        );
        hits
    }

    /// The slot of the gadget `id`, while the gadget runs.
    fn active_slot(&self, id: &GadgetId) -> Option<&GadgetSlot> {
        self.slots
            .iter()
            .find(|slot| slot.gadget.id() == id && slot.is_active())
    }

    /// Where `query` goes: plain, behind a gadget's search prefix, or
    /// behind a view prefix. In memory, no gadget is called.
    pub fn route(&self, query: &str) -> Route {
        route_of(&self.slots, query)
    }

    /// The prefix `gadget`'s view `view` declares, while the gadget runs.
    /// Whether it routes to the view is `route`'s to say: another gadget
    /// may hold the same prefix.
    pub fn view_prefix(&self, gadget: &GadgetId, view: &str) -> Option<String> {
        let slot = self.active_slot(gadget)?;
        slot.views()
            .iter()
            .find(|info| info.name == view)
            .and_then(|info| info.prefix.clone())
    }

    /// The sessions of the running gadget `gadget`.
    fn sessions_of(
        &self,
        gadget: &GadgetId,
    ) -> Option<Arc<dyn torchsnap_gadget_services::host_api::views::ViewSessions>> {
        let slot = self.active_slot(gadget)?;
        slot.view_sessions()
    }

    /// Open the view `request.view` of `gadget`. Its messages go to `sink`.
    /// In memory: the gadget's lane runs the guest call.
    pub fn open_view(
        &self,
        gadget: &GadgetId,
        request: torchsnap_gadget_services::host_api::views::OpenView,
        sink: torchsnap_gadget_services::host_api::views::ViewSink,
    ) -> Result<
        torchsnap_gadget_services::host_api::views::SessionId,
        torchsnap_gadget_services::host_api::views::OpenRefused,
    > {
        use torchsnap_gadget_services::host_api::views::OpenRefused;
        let slot = self.active_slot(gadget).ok_or(OpenRefused::Closed)?;
        if !slot.views().iter().any(|view| view.name == request.view) {
            return Err(OpenRefused::NoSuchView(request.view));
        }
        let sessions = slot.view_sessions().ok_or(OpenRefused::Closed)?;
        sessions.open(request, sink)
    }

    /// Queue `event` for `gadget`'s session. Returns its `seq`, `None` when
    /// the session is not open.
    pub fn send_view(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        event: torchsnap_gadget_services::host_api::views::UiEvent,
        stamp: Option<UserStamp>,
    ) -> Option<u64> {
        self.sessions_of(gadget)?.send(session, event, stamp)
    }

    /// Run the action in `slot` of the stop at `path` of `gadget`'s session
    /// tree `version`, as the user asked at `stamp`. `false` when it was
    /// dropped: the session, the version or the action is gone. A run
    /// action of an item counts as a use of it for the view's frecency,
    /// written off the caller's thread.
    pub fn activate_view(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        version: u64,
        path: &str,
        slot: Slot,
        stamp: UserStamp,
    ) -> bool {
        let Some(sessions) = self.sessions_of(gadget) else {
            return false;
        };
        let Some(activated) = sessions.activate(session, version, path, slot, stamp) else {
            return false;
        };
        let views = self
            .slots
            .iter()
            .find(|slot| slot.gadget.id() == gadget)
            .map(GadgetSlot::views);
        let records = views
            .iter()
            .flat_map(|views| views.iter())
            .find(|view| view.name == activated.view)
            .is_some_and(|view| view.record_frecency);
        if let Some(key) = view_frecency_key(&activated, slot, records) {
            let frecency = Arc::clone(&self.frecency);
            let entry = EntryRef::new(gadget.clone(), key);
            torchsnap_base::runtime::spawn_blocking(move || frecency.record(&entry));
        }
        true
    }

    /// The launcher painted `gadget`'s session tree `version`.
    pub fn report_view_painted(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        version: u64,
    ) {
        if let Some(sessions) = self.sessions_of(gadget) {
            sessions.report_painted(session, version);
        }
    }

    /// The launcher shows `excerpt` of `gadget`'s session's collection, as
    /// [`torchsnap_gadget_services::host_api::views::ViewSessions::want_excerpt`] takes it.
    pub fn want_view_excerpt(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        excerpt: torchsnap_gadget_services::host_api::views::CollectionExcerpt,
    ) {
        if let Some(sessions) = self.sessions_of(gadget) {
            sessions.want_excerpt(session, excerpt);
        }
    }

    /// Open link `index`, in reading order, of the markdown at `path` of
    /// `gadget`'s session tree `version`, as the user asked at `stamp`.
    /// What it opens, or why not.
    pub fn open_view_link(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        version: u64,
        path: &str,
        index: usize,
        stamp: UserStamp,
    ) -> Result<
        torchsnap_gadget_ui::link::ValidLink,
        torchsnap_gadget_services::host_api::views::LinkRefused,
    > {
        self.sessions_of(gadget)
            .ok_or(torchsnap_gadget_services::host_api::views::LinkRefused::NotOpen)?
            .open_link(session, version, path, index, stamp)
    }

    /// The user closed the overlay at `path` of `gadget`'s session tree
    /// `version` without one of its actions, at `stamp`. `true` when its
    /// dismiss command was queued.
    pub fn dismiss_view_overlay(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
        version: u64,
        path: &str,
        stamp: UserStamp,
    ) -> bool {
        self.sessions_of(gadget)
            .and_then(|sessions| sessions.dismiss(session, version, path, stamp))
            .is_some()
    }

    /// End `gadget`'s session.
    pub fn close_view(
        &self,
        gadget: &GadgetId,
        session: torchsnap_gadget_services::host_api::views::SessionId,
    ) {
        if let Some(sessions) = self.sessions_of(gadget) {
            sessions.close(session);
        }
    }

    /// Catalog search as a static method so it can run on
    /// `spawn_blocking` without borrowing `&self`.
    ///
    /// Calls `entries()` on every gadget. A native gadget returns its
    /// list, a WASM gadget the list it published last, without a call
    /// into the guest; query-only gadgets return the default empty list.
    ///
    /// The entries are matched with `ui::Matcher`, the matcher a gadget
    /// ranks its own rows with, so the scores of both sort together. An
    /// entry's texts are its title and its keywords: each scores on its
    /// own and the best wins; when none holds every word of the query,
    /// the texts joined score once more.
    fn search_catalogs_static(
        console: &Log,
        gadgets: &[Arc<dyn Gadget>],
        frecency: &FrecencyStore,
        query: &str,
    ) -> Hits {
        let matcher = torchsnap_gadget_ui::ui::Matcher::new(query);
        let mut lists = Vec::new();
        let mut ranked: Vec<CatalogHit> = Vec::new();

        for gadget in gadgets {
            // Disabled gadgets are already filtered out by the caller.
            let source = gadget.id().clone();

            // Track where this gadget's hits start so we can
            // apply frecency scores to just this slice afterwards.
            let gadget_start = ranked.len();

            let Some(entries) = call_in_search(console, &source, "entries", || gadget.entries())
            else {
                continue;
            };
            let list = index_u32(lists.len());
            let mut texts: Vec<Cow<'_, str>> = Vec::new();

            for (at, entry) in entries.iter().enumerate() {
                // The row draws the title cleaned, and its marks are
                // counted in that text, so the match runs on it too. A
                // plain title, as nearly all are, is borrowed as it is;
                // titles of WASM catalogs are cleaned already.
                texts.clear();
                texts.push(torchsnap_ui_kit::text::clean_line_cow(&entry.title));
                texts.extend(entry.keywords.iter().map(|keyword| keyword.as_str().into()));
                let Some(score) = matcher.score(&texts) else {
                    continue;
                };
                ranked.push(CatalogHit {
                    list,
                    entry: index_u32(at),
                    score,
                });
            }
            drop(texts);

            // Apply frecency bonuses to this gadget's hits.
            let mut used: Vec<UsedHit<'_>> = ranked[gadget_start..]
                .iter_mut()
                .map(|hit| UsedHit {
                    id: &entries[hit.entry as usize].id,
                    score: &mut hit.score,
                })
                .collect();
            frecency.apply_scores(&source, &mut used);
            drop(used);

            lists.push((source, entries));
        }

        // Sort catalog hits by the composite key of `cmp_sort_key` before
        // they go to the launcher.
        ranked.sort_by(|a, b| {
            let (a_source, a_entries) = &lists[a.list as usize];
            let (b_source, b_entries) = &lists[b.list as usize];
            b.score
                .cmp(&a.score)
                .then_with(|| a_source.cmp(b_source))
                .then_with(|| {
                    a_entries[a.entry as usize]
                        .id
                        .cmp(&b_entries[b.entry as usize].id)
                })
        });

        Hits::matched(matcher, lists, ranked)
    }

    // =========================================================
    // Execute / Message Routing
    // =========================================================

    /// Run the action in `slot` of `entry`: hand its command to the gadget
    /// that owns the entry.
    ///
    /// Tokio runtime precondition: callers must invoke this from a
    /// thread that has a current Tokio runtime (a worker or a
    /// `spawn_blocking` task on a multi-thread runtime). A thread
    /// without a runtime, such as the main thread, does **not** satisfy
    /// this precondition: its caller wraps the call in
    /// `tokio::task::spawn_blocking`.
    ///
    /// `stamp` is the user interaction behind the call (the key press that
    /// ran the action); the gadget lends it to the requests the action
    /// starts.
    pub fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<Vec<Effect>> {
        let EntryRef {
            gadget: source,
            item: item_id,
        } = entry;
        let command = match resolve_and_record_use(&self.entry_store, &self.frecency, entry, slot) {
            Ok(command) => {
                if slot != Slot::OpenSettings && !records_use(item_id) {
                    torchsnap_base::record!(
                        self.console.for_gadget(source.as_str()),
                        Warn,
                        "gadget.execute",
                        entry = item_id.as_str();
                        "Entry '{item_id}' of {source} is not recorded for frecency: the prefix `view:` of a key is reserved for the items of views"
                    );
                }
                command
            }
            Err(Unresolved::UnknownEntry) => {
                torchsnap_base::record!(
                    self.console.for_gadget(source.as_str()),
                    Debug,
                    "gadget.execute",
                    entry = item_id.as_str();
                    "Entry '{item_id}' of {source} is not among the rows of the search, nothing ran: a refresh may have taken it off"
                );
                return Ok(Vec::new());
            }
            Err(Unresolved::EmptySlot) => {
                torchsnap_base::record!(
                    self.console.for_gadget(source.as_str()),
                    Error,
                    "gadget.execute",
                    entry = item_id.as_str();
                    "Entry '{item_id}' of {source} has no action in slot {slot:?} (bug: the UI should only offer filled slots)"
                );
                return Ok(Vec::new());
            }
        };

        self.run_command(source, &command, stamp)
    }

    /// Hand `command` to `source`'s gadget and apply what it answers.
    fn run_command(
        &self,
        source: &GadgetId,
        command: &str,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<Vec<Effect>> {
        let gadget_slot = find_dispatch_target(&self.slots, source)?;
        let outcome = gadget_slot.gadget.execute(command, stamp)?;
        Ok(apply_effects(
            &*self.services,
            &self.status,
            &self.refresh,
            &self.console.with_op(outcome.op),
            source,
            EntryPoint::Result,
            outcome.effects,
        ))
    }

    /// Run the action in `slot` of the inline view `(source, key, serial)`:
    /// hand its command to the gadget that drew it. A view that is no
    /// longer the one on screen runs nothing, quietly: the key press meant
    /// an earlier view.
    ///
    /// The Tokio runtime precondition of [`GadgetHost::execute`] holds
    /// here too, and `stamp` is the user interaction behind the call.
    pub fn execute_inline(
        &self,
        source: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<Vec<Effect>> {
        let command = match self.entry_store.inline_command(source, key, serial, slot) {
            Ok(command) => command,
            Err(InlineUnresolved::Stale) => {
                torchsnap_base::record!(
                    self.console.for_gadget(source.as_str()),
                    Debug,
                    "gadget.execute",
                    entry = key;
                    "The inline view '{key}' of {source} is not the one on screen any more, nothing ran"
                );
                return Ok(Vec::new());
            }
            Err(InlineUnresolved::EmptySlot) => {
                torchsnap_base::record!(
                    self.console.for_gadget(source.as_str()),
                    Error,
                    "gadget.execute",
                    entry = key;
                    "The inline view '{key}' of {source} has no action in slot {slot:?} (bug: the UI should only offer filled slots)"
                );
                return Ok(Vec::new());
            }
        };
        self.run_command(source, &command, stamp)
    }

    /// The tree of a stats item of `source`'s settings page. Every gadget's
    /// tree, WASM or native, is checked here as a display-only tree; one the
    /// host refuses is the item's error.
    pub fn stats(
        &self,
        source: &GadgetId,
        item: &str,
    ) -> anyhow::Result<torchsnap_ui_kit::Primitive<String>> {
        use torchsnap_gadget_ui_host::{Caps, FromWire, Root};
        let tree = find_dispatch_target(&self.slots, source)?
            .gadget
            .stats(item)?;
        torchsnap_ui_kit::Primitive::from_wire(&tree, Root::Stats, &Caps::HOST).map_err(|refusal| {
            anyhow::anyhow!("the gadget answered stats with a tree the host refused: {refusal}")
        })
    }

    /// Runs an action item of `source`'s settings page. `stamp` is that of
    /// the click on its button.
    pub fn settings_action(
        &self,
        source: &GadgetId,
        item: &str,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply>
    {
        find_dispatch_target(&self.slots, source)?
            .gadget
            .settings_action(item, stamp)
    }

    // =========================================================
    // Shutdown
    // =========================================================

    /// Disable all gadgets during app exit.
    pub fn disable_all(&self) {
        disable_slots(&self.slots);
    }

    // =========================================================
    // Settings Change Dispatch
    // =========================================================

    /// Handle a settings change event from the store. Routes
    /// `enabled.<id>` changes to the host-managed lifecycle and
    /// `gadgets.<id>.*` changes to the gadget's `setting_changed`.
    ///
    /// Called by the settings dispatcher (`settings_dispatch.rs`).
    /// Both paths go through the gadget's `CoalescingDispatcher`
    /// for serialization and dedup.
    pub fn handle_setting_changed(&self, key: &str, value: serde_json::Value) {
        deliver_setting_change(&self.slots, key, value);
    }
}

/// How long switching a native gadget off waits for a running call of its
/// views.
const NATIVE_VIEWS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Disable every gadget for the exit of the app.
///
/// Every slot stops taking changes first, so nothing starts while the
/// others are disabled. The quit waits for every gadget: an `enable()`
/// still in flight holds the slot's lock and finishes before `disable()`
/// runs. A gadget that is not running has nothing to disable.
///
/// A panic of one gadget is caught and recorded, and the quit goes on with
/// the rest: left to unwind, it would skip the `disable()` of every gadget
/// after it.
fn disable_slots(slots: &[GadgetSlot]) {
    disable_slots_within(slots, QUIT_TIMEOUT);
}

/// `disable_slots` with `quit_wait` as the time the calls still running get
/// before they are cut.
fn disable_slots_within(slots: &[GadgetSlot], quit_wait: std::time::Duration) {
    for slot in slots {
        slot.shutting_down.store(true, Ordering::SeqCst);
    }
    // Every gadget starts winding down before the first one is waited for,
    // and all of them share one deadline, so a slow gadget does not add its
    // wait to the next one's.
    for slot in slots {
        if let Some(native) = &slot.native {
            native.begin_shutdown();
        }
        quit_call(slot, "begin_shutdown", || slot.gadget.begin_shutdown());
    }
    let deadline = std::time::Instant::now() + quit_wait;
    // `running` is cleared before `disable_by` starts, so the gadget being
    // disabled is marked here for as long as that call lasts.
    let disabling: Vec<AtomicBool> = slots.iter().map(|_| AtomicBool::new(false)).collect();
    let disabling = &disabling;
    std::thread::scope(|scope| {
        // The watchdog cuts every call that still runs at the deadline, so
        // the abort windows of the gadgets overlap. The quit ends its wait
        // early by dropping `quit_done`.
        let (quit_done, quit_over) = std::sync::mpsc::channel::<()>();
        scope.spawn(move || {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if quit_over.recv_timeout(left) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                for (slot, disabling) in slots.iter().zip(disabling) {
                    let alive =
                        slot.running.load(Ordering::SeqCst) || disabling.load(Ordering::SeqCst);
                    if alive {
                        slot.gadget.abort_calls();
                    }
                }
            }
        });
        // Every gadget is disabled on a thread of its own, so the quit lasts
        // as long as the slowest gadget and not as long as all of them.
        let disables: Vec<_> = slots
            .iter()
            .zip(disabling)
            .map(|(slot, disabling)| scope.spawn(move || disable_slot(slot, disabling, deadline)))
            .collect();
        for disable in disables {
            torchsnap_base::best_effort::discard(
                disable.join(),
                "a panic of the gadget is recorded by `quit_call`, and the others go on",
            );
        }
        drop(quit_done);
    });
}

/// Disables the gadget of `slot` for the quit: ends its native views, waits
/// for the calls that still run, and runs its `disable()` unless it is off
/// already. `disabling` is set for as long as the `disable()` runs, so the
/// watchdog of the quit knows a gadget in it is alive.
fn disable_slot(slot: &GadgetSlot, disabling: &AtomicBool, deadline: std::time::Instant) {
    let mut views_idle = true;
    quit_call(slot, "close the views", || {
        views_idle = slot.stop_native_views(deadline);
    });
    // A view's call that still runs keeps the gadget's `disable`
    // from running beside it.
    if !views_idle {
        return;
    }
    let _lifecycle = slot
        .lifecycle
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Marked before `running` is cleared, so the watchdog never
    // sees a gadget that is about to be disabled as already off.
    disabling.store(slot.running.load(Ordering::SeqCst), Ordering::SeqCst);
    if slot.running.swap(false, Ordering::SeqCst) {
        slot.enabled.store(false, Ordering::SeqCst);
        quit_call(slot, "disable", || slot.gadget.disable_by(deadline));
    }
    disabling.store(false, Ordering::SeqCst);
}

/// Run one call of a search into `gadget`'s code. A panic of it is recorded
/// on the gadget's console and answers `None`: the gadget has no part in
/// this search, and the other gadgets' answers reach the launcher.
fn call_in_search<T>(
    console: &Log,
    gadget: &GadgetId,
    call: &str,
    work: impl FnOnce() -> T,
) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        torchsnap_base::panics::recovering(work)
    }))
    .map_err(|payload| {
        torchsnap_base::record!(
            console.for_gadget(gadget.as_str()),
            Error,
            "gadget.search";
            "The gadget panicked in {call}(): {}",
            torchsnap_base::panics::panic_message(payload.as_ref())
        );
    })
    .ok()
}

/// Run one call of the quit into `slot`'s gadget, and record a panic of it
/// on the gadget's console instead of letting it unwind.
fn quit_call(slot: &GadgetSlot, call: &str, work: impl FnOnce()) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        torchsnap_base::panics::recovering(work)
    }));
    if let Err(payload) = outcome {
        torchsnap_base::record!(
            slot.console.for_gadget(slot.gadget.id().as_str()),
            Error,
            "gadget.disable";
            "The gadget panicked in {call}() while the app quit: {}",
            torchsnap_base::panics::panic_message(payload.as_ref())
        );
    }
}

/// How long a quitting app waits for the calls gadgets still run before it
/// cuts them: the time every gadget has to tear down, however it is turned
/// off.
const QUIT_TIMEOUT: std::time::Duration = torchsnap_gadget_runtime::runtime::limits::TEARDOWN_LIMIT;

/// Hand a settings change to the slot of the gadget its key belongs
/// to; keys of no registered gadget are ignored.
fn deliver_setting_change(slots: &[GadgetSlot], key: &str, value: serde_json::Value) {
    let Some((gadget_id, change)) = route_setting_key(key) else {
        return;
    };
    let Some(slot) = slots.iter().find(|s| *s.gadget.id() == gadget_id) else {
        return;
    };
    slot.submit(change, value);
}

// =========================================================
// Execute Helpers (standalone for testability)
// =========================================================

/// Why an execute request found no command to run.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unresolved {
    /// The entry is not in the current search's entry store.
    UnknownEntry,
    /// The entry has no action in the requested slot.
    EmptySlot,
}

/// The frecency key a view activation is recorded under, the view's name
/// and the item's key under the gadget's id, so a view item never shares
/// a key with one of the gadget's rows. Only a view that asks for it
/// records, only an item's action counts, and opening its settings
/// inspects the item rather than using it.
fn view_frecency_key(
    activated: &torchsnap_gadget_services::host_api::views::Activated,
    slot: Slot,
    records: bool,
) -> Option<ItemId> {
    if !records || slot == Slot::OpenSettings {
        return None;
    }
    let key = activated.item_key.as_ref()?;
    Some(ItemId::new(format!("view:{}:{key}", activated.view)))
}

/// Whether a use of the result row `item_id` is recorded. The prefix
/// `view:` belongs to the items of views, which are recorded as
/// `view:<view>:<key>`, so a row whose key starts with it would count for
/// the item of a view of that name.
fn records_use(item_id: &ItemId) -> bool {
    !torchsnap_gadget_services::host_api::frecency::is_view_item(item_id.as_str())
}

/// Resolve the command in `slot` of the stored entry and record the
/// selection for frecency. Recording happens before the gadget runs
/// the command, so a use counts even when the action fails. An
/// unresolved action ran nothing, and opening an entry's settings
/// inspects it rather than using it, so neither is recorded.
fn resolve_and_record_use(
    store: &EntryStore,
    frecency: &FrecencyStore,
    entry: &EntryRef,
    slot: Slot,
) -> Result<String, Unresolved> {
    let command = store.command(entry, slot)?;
    if slot != Slot::OpenSettings && records_use(&entry.item) {
        frecency.record(entry);
    }
    Ok(command)
}

// =========================================================
// Search Helpers (standalone for testability)
// =========================================================

/// A position in a list of a search, as a [`CatalogHit`] holds it.
fn index_u32(at: usize) -> u32 {
    u32::try_from(at).expect("a catalog holds far fewer entries than a u32 counts")
}

/// A catalog hit as the frecency bonus sees it.
struct UsedHit<'a> {
    id: &'a ItemId,
    score: &'a mut u32,
}

impl FrecencyTarget for UsedHit<'_> {
    fn item_id(&self) -> &ItemId {
        self.id
    }
    fn boost_score(&mut self, bonus: u32) {
        *self.score = self.score.saturating_add(bonus);
    }
}

/// The rows of a `GadgetResponse`, each tagged with the gadget that
/// answered.
fn process_gadget_response(response: GadgetResponse, source: &GadgetId) -> Vec<SourcedEntry> {
    match response {
        GadgetResponse::Results(results) => results,
        GadgetResponse::WithInline { results, .. } => results.unwrap_or_default(),
    }
    .into_iter()
    .map(|r| SourcedEntry::new(source.clone(), r))
    .collect()
}

/// Where a query goes: to every gadget, or behind a prefix to one gadget's
/// `search` or to one of its views.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// No prefix matched: every active gadget is asked.
    Plain,
    /// Behind `prefix`, the gadget's `search` answers alone.
    Search { gadget: GadgetId, prefix: String },
    /// Behind `prefix`, the launcher shows the gadget's view `view`, and
    /// no gadget's `search` runs.
    View {
        gadget: GadgetId,
        view: String,
        prefix: String,
    },
}

/// What a claimed prefix leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PrefixTarget {
    Search,
    View(String),
}

/// The slot whose prefix is the longest match for `query`, the prefix and
/// what it leads to. Disabled gadgets are skipped.
fn best_prefix(slots: &[GadgetSlot], query: &str) -> Option<(usize, String, PrefixTarget)> {
    prefix_owners(slots)
        .into_iter()
        .filter(|(prefix, _)| query.starts_with(prefix.as_str()))
        .max_by_key(|(prefix, _)| prefix.len())
        .map(|(prefix, (owner, target))| (owner, prefix, target))
}

/// Find the gadget whose prefix is the longest match for `query`, whether
/// the prefix leads to its `search` or to one of its views. Returns `None`
/// when no prefix matches.
fn find_prefix_match<'a>(
    slots: &'a [GadgetSlot],
    query: &str,
) -> Option<(&'a Arc<dyn Gadget>, String)> {
    best_prefix(slots, query).map(|(owner, prefix, _)| (&slots[owner].gadget, prefix))
}

/// Where `query` goes.
fn route_of(slots: &[GadgetSlot], query: &str) -> Route {
    match best_prefix(slots, query) {
        None => Route::Plain,
        Some((owner, prefix, PrefixTarget::Search)) => Route::Search {
            gadget: slots[owner].gadget.id().clone(),
            prefix,
        },
        Some((owner, prefix, PrefixTarget::View(view))) => Route::View {
            gadget: slots[owner].gadget.id().clone(),
            view,
            prefix,
        },
    }
}

/// Every prefix a gadget claims, its search prefixes first, with what each
/// leads to.
fn claimed_prefixes(slot: &GadgetSlot) -> Vec<(String, PrefixTarget)> {
    let search = slot
        .gadget
        .search_prefixes()
        .iter()
        .map(|prefix| (prefix.clone(), PrefixTarget::Search))
        .collect::<Vec<_>>();
    let views = slot.views();
    let views = views.iter().filter_map(|view| {
        view.prefix
            .clone()
            .map(|prefix| (prefix, PrefixTarget::View(view.name.clone())))
    });
    search.into_iter().chain(views).collect()
}

/// The slot that owns each prefix some active gadget claims, and what the
/// prefix leads to there. Two gadgets can claim the same prefix, as a
/// search prefix or a view prefix alike: a gadget that ships with the app
/// wins, else the one that started first. The loser keeps its other
/// prefixes.
fn prefix_owners(
    slots: &[GadgetSlot],
) -> std::collections::BTreeMap<String, (usize, PrefixTarget)> {
    // Smaller wins: bundled before user, then earlier start, then slot
    // order. A slot whose start has not been noted yet counts as the
    // latest one.
    let rank = |index: usize| {
        let slot = &slots[index];
        let bundled = slot.is_bundled();
        let order = match slot.start_order.load(Ordering::SeqCst) {
            0 => u64::MAX,
            order => order,
        };
        (!bundled, order, index)
    };

    let mut owners: std::collections::BTreeMap<String, (usize, PrefixTarget)> =
        std::collections::BTreeMap::new();
    for (index, slot) in slots.iter().enumerate() {
        if !slot.is_active() {
            continue;
        }
        for (prefix, target) in claimed_prefixes(slot) {
            match owners.get(&prefix) {
                Some(&(owner, _)) if rank(owner) <= rank(index) => {}
                _ => {
                    owners.insert(prefix, (index, target));
                }
            }
        }
    }
    owners
}

/// The prefixes the gadget `id` claims while it runs, its search prefixes
/// first, each with the gadget that owns it instead when this one lost it.
fn prefix_claims(slots: &[GadgetSlot], id: &GadgetId) -> Vec<PrefixClaim> {
    let Some(own) = slots.iter().position(|slot| slot.gadget.id() == id) else {
        return Vec::new();
    };
    if !slots[own].is_active() {
        return Vec::new();
    }
    let owners = prefix_owners(slots);
    let views = slots[own].views();
    let title_of = |name: &str| {
        views
            .iter()
            .find(|view| view.name == name)
            .and_then(|view| view.title.clone())
    };
    claimed_prefixes(&slots[own])
        .into_iter()
        .map(|(prefix, target)| PrefixClaim {
            lost_to: owners
                .get(&prefix)
                .filter(|&&(owner, _)| owner != own)
                .map(|&(owner, _)| slots[owner].gadget.id().clone()),
            prefix,
            view_title: match &target {
                PrefixTarget::Search => None,
                PrefixTarget::View(view) => title_of(view),
            },
            view: match target {
                PrefixTarget::Search => None,
                PrefixTarget::View(view) => Some(view),
            },
        })
        .collect()
}

/// Find the slot that `execute` and the settings page items dispatch to.
/// A disabled gadget is refused here, so a call that races a disable
/// never reaches a gadget whose runtime state is torn down.
fn find_dispatch_target<'a>(
    slots: &'a [GadgetSlot],
    source: &GadgetId,
) -> anyhow::Result<&'a GadgetSlot> {
    let slot = slots
        .iter()
        .find(|s| s.gadget.id() == source)
        .ok_or_else(|| anyhow::anyhow!("unknown gadget source: {source}"))?;
    if !slot.is_active() {
        anyhow::bail!("gadget `{source}` is disabled");
    }
    Ok(slot)
}

fn settings_pages_of(
    slots: &[GadgetSlot],
) -> std::collections::HashMap<GadgetId, torchsnap_base::settings::page::SettingsPage> {
    slots
        .iter()
        .filter_map(|slot| {
            slot.gadget
                .settings_page()
                .map(|page| (slot.gadget.id().clone(), page))
        })
        .collect()
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "tests.rs"]
pub(crate) mod tests;

// =========================================================
// Tests: what the host asks of `HostServices`
// =========================================================

#[cfg(test)]
mod host_services_tests;
