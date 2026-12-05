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
// - Settings change dispatch via CoalescingDispatcher
// - Global shortcut registration and reactive re-registration
// - Search routing (nucleo + prefix matching)
// - Action execution and message routing
// - Shutdown (disable all gadgets)
//
// Shared as `Arc<GadgetHost>`, no Mutex needed
// since all fields are either immutable after init or use
// interior mutability (AtomicBool, watch channels).
// =========================================================

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use anyhow::Context as _;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::commands::types::{
    Effect, GadgetResponse, HostEffect, InlineAnswer, InlineOffer, InlineView, ResultSource,
    ScoredEntry, SearchMessage, Slot, SourcedEntry,
};
use crate::console::{Collector, Log};
use crate::entry_store::{EntryStore, InlineUnresolved, SearchGeneration, SearchOrder};
use crate::error::SharedError;
use crate::frecency::FrecencyStore;
use crate::gadget_notes::GadgetNotes;
use crate::gadget_status::{
    CrashNotes, EnableFailures, ProblemNotes, StatusAnnouncer, apply_enabled_setting, retry_with,
    start_gadget,
};
use crate::gadgets::{CrashHook, Gadget, GadgetEffectSink, PrefixClaim, UserStamp};
use crate::host::{HostEvent, HostServices, ShortcutRegistration};
use crate::icons::IconCache;
use crate::inline_pool::InlinePool;
use crate::network::website_metadata::WebsiteMetadataService;
use crate::search_refresh::{RefreshHub, Searched};
use crate::settings::coalescing_dispatcher::CoalescingDispatcher;
use crate::settings::{SettingsInit, SettingsStore};
use crate::shortcuts::{
    LAUNCHER_SETTINGS_KEY, Shortcut, ShortcutPlan, ShortcutProblem, ShortcutProblems,
    ShortcutRequest, plan_shortcuts,
};
use crate::sinks::ResultSink;
use crate::unicode::Utf16Positions;
use crate::wasm::source::GadgetSourceKind;

// =========================================================
// ProvisioningContext — host-internal
// =========================================================

/// Bundled runtime context for building gadget capabilities.
///
/// Host-internal — gadgets never see this struct. Constructed
/// once in `lib.rs::setup` and passed to `register_with_caps`
/// and `initialize_and_start`.
pub struct ProvisioningContext {
    pub services: Arc<dyn HostServices>,
    pub store: Arc<dyn SettingsStore>,
    pub frecency: Arc<FrecencyStore>,
    pub icon_cache: Arc<IconCache>,
    pub metadata_service: Arc<WebsiteMetadataService>,
}

impl Clone for ProvisioningContext {
    fn clone(&self) -> Self {
        Self {
            services: Arc::clone(&self.services),
            store: Arc::clone(&self.store),
            frecency: Arc::clone(&self.frecency),
            icon_cache: Arc::clone(&self.icon_cache),
            metadata_service: Arc::clone(&self.metadata_service),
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
    caps: Arc<crate::caps::ProvisionedCaps>,
    factory: F,
    source_kind: GadgetSourceKind,
    links: SlotLinks,
    console: Log,
) -> anyhow::Result<GadgetSlot>
where
    G: Gadget + 'static,
    F: FnOnce(Arc<crate::caps::ProvisionedCaps>) -> anyhow::Result<G>,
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
    problems: &ProblemNotes,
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
        } => match owner.handle_shortcut_stamped(shortcut_id, services.interaction_stamp()) {
            Ok(outcome) => {
                apply_host_effect(services, outcome.host);
                apply_effects(
                    services,
                    problems,
                    refresh,
                    console,
                    gadget_id,
                    EntryPoint::Shortcut,
                    outcome.effects,
                );
            }
            Err(e) => {
                crate::record!(
                    console.for_gadget(gadget_id),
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
fn report_problem(problems: &ProblemNotes, gadget_id: &str, text: String) {
    problems.record(gadget_id, crate::gadget_status::clean_problem_text(&text));
}

/// Hands the effects of a gadget's background calls to the host services.
struct ServicesSink {
    services: Arc<dyn HostServices>,
    problems: Arc<ProblemNotes>,
    refresh: Arc<RefreshHub>,
    console: Log,
}

impl GadgetEffectSink for ServicesSink {
    /// A stamp that outlived [`UserStamp::LIFETIME`] while the effects
    /// travelled is no stamp, and without a live stamp the launcher may
    /// neither be dismissed nor get a line: both would answer an
    /// interaction that is long over.
    fn apply(&self, gadget_id: &str, stamp: Option<UserStamp>, effects: Vec<Effect>) {
        let now = std::time::Instant::now();
        let stamp = stamp.filter(|stamp| stamp.is_alive(now));
        let mut for_launcher = Vec::new();
        for effect in effects {
            match effect {
                Effect::ReportProblem(text) => report_problem(&self.problems, gadget_id, text),
                Effect::ClearProblem => self.problems.clear(gadget_id),
                Effect::RerunQuery => self.refresh.ask(gadget_id),
                Effect::Dismiss | Effect::ShowMessage(_) if stamp.is_none() => {
                    crate::record!(
                        self.console.for_gadget(gadget_id),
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
}

// =========================================================
// What a native gadget's outcome asks of the host
// =========================================================

/// Do the host's share of a gadget's outcome.
fn apply_host_effect(services: &dyn HostServices, effect: Option<HostEffect>) {
    match effect {
        Some(HostEffect::Quit) => services.quit(),
        Some(HostEffect::ShowSettings) => services.show_settings(None),
        Some(HostEffect::ShowDevtools) => services.show_devtools(),
        None => {}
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
    problems: &ProblemNotes,
    refresh: &RefreshHub,
    console: &Log,
    gadget_id: &str,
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
            (_, Effect::ReportProblem(text)) => report_problem(problems, gadget_id, text),
            (_, Effect::ClearProblem) => problems.clear(gadget_id),
            (_, Effect::RerunQuery) => refresh.ask(gadget_id),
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
        crate::record!(
            console.for_gadget(gadget_id),
            Warn,
            "gadget.effect",
            effect = "show-message";
            "Dropped the show-message effect of {gadget_id} at a result entry point: the launcher shows only the first message, and none when it closes or opens a view"
        );
    } else if unshown_messages > 1 {
        crate::record!(
            console.for_gadget(gadget_id),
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
            crate::record!(
                console.for_gadget(gadget_id),
                Warn,
                "gadget.effect",
                effect = name;
                "Dropped the {name} effect of {gadget_id} at a {} entry point: it has no meaning there",
                entry_point.name()
            );
        } else {
            crate::record!(
                console.for_gadget(gadget_id),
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
        gadget_id: String,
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

/// Wraps a gadget with host-managed lifecycle state. The host
/// owns the enabled flag and the settings dispatcher — gadgets
/// never manage their own enabled state.
/// What a slot reports to and writes through on the host that owns it.
#[derive(Clone)]
struct SlotLinks {
    /// The host's record of enable failures.
    failures: Arc<EnableFailures>,
    /// Why gadgets that crashed were turned off.
    crashes: Arc<CrashNotes>,
    /// What running gadgets reported as wrong.
    problems: Arc<ProblemNotes>,
    /// Told when a gadget starts or stops running.
    status: Arc<StatusAnnouncer>,
    /// The settings a crash writes the gadget's switch to.
    store: Arc<dyn SettingsStore>,
    /// Wakes the host's shortcut reactor after a switch change.
    shortcut_signal: mpsc::Sender<()>,
    /// The ids of `gadgets/bundled.toml`, shared with the host.
    bundled_dev_ids: BundledDevIds,
    /// The search on screen, where a gadget that stops takes its inline
    /// view back.
    refresh: Arc<RefreshHub>,
}

/// The ids of `gadgets/bundled.toml` a debug build reads: a development
/// gadget with one of them ships with the app. The loader writes the list
/// once it registered the slots, so the slots share it with the host.
type BundledDevIds = Arc<std::sync::RwLock<Vec<String>>>;

/// The next place in the order gadgets start in, shared by all slots. Only
/// the order of two values matters, so one counter for the process serves
/// every host.
static NEXT_START: AtomicU64 = AtomicU64::new(1);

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

    /// The host's record of enable failures. The slot holds it so the
    /// handler does not depend on which caller drains the dispatcher.
    failures: Arc<EnableFailures>,

    /// Why gadgets that crashed were turned off.
    crashes: Arc<CrashNotes>,

    /// What running gadgets reported as wrong.
    problems: Arc<ProblemNotes>,

    /// Told when this gadget starts or stops running.
    status: Arc<StatusAnnouncer>,

    /// Wakes the host's shortcut reactor after a switch change.
    shortcut_signal: mpsc::Sender<()>,

    /// Whether the gadget's `enable()` returned and no `disable()` or crash
    /// followed. `enabled` only says it is meant to run, and is already
    /// set before the first start, so `running` decides whether a start
    /// or a `disable()` is due.
    running: Arc<AtomicBool>,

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
    native: Option<crate::wasm::native_ui::NativeViews>,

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
            failures,
            crashes,
            problems,
            status,
            store,
            shortcut_signal,
            bundled_dev_ids,
            refresh,
        } = links;
        let enabled = Arc::new(AtomicBool::new(true));
        let running = Arc::new(AtomicBool::new(false));
        let shutting_down = Arc::new(AtomicBool::new(false));
        let host_notes = crate::gadget_status::HostNotes::new(
            gadget.id(),
            Arc::clone(&problems),
            console.for_gadget(gadget.id()),
        );
        crate::runtime::ImagePool::shared().watch_gadget(host_notes.clone());
        gadget.set_host_notes(host_notes);
        gadget.set_crash_hook(crash_hook(
            gadget.id().to_string(),
            CrashHookState {
                enabled: Arc::clone(&enabled),
                running: Arc::clone(&running),
                shutting_down: Arc::clone(&shutting_down),
            },
            Arc::clone(&crashes),
            Arc::clone(&problems),
            store,
            shortcut_signal.clone(),
            console.for_gadget(gadget.id()),
        ));
        let native = gadget.ui().map(|ui| {
            crate::wasm::native_ui::NativeViews::new(
                ui,
                gadget.id(),
                console.for_gadget(gadget.id()),
            )
        });
        Self {
            native,
            gadget,
            source_kind,
            enabled,
            dispatcher: CoalescingDispatcher::new(),
            failures,
            crashes,
            problems,
            status,
            shortcut_signal,
            running,
            start_order: AtomicU64::new(0),
            launch_rank: AtomicU64::new(0),
            lifecycle: std::sync::Mutex::new(()),
            shutting_down,
            console,
            native_views_wait: NATIVE_VIEWS_WAIT,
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
    /// was turned off, crashed (the crash's switch write comes back here
    /// as a change), or a start that a search reached failed.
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

    fn view_sessions(&self) -> Option<Arc<dyn crate::views::ViewSessions>> {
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
                crate::panics::recovering(|| match change {
                    SlotChange::Enabled => {
                        let new_enabled = value.as_bool().unwrap_or(true);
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
                            &self.failures,
                            &self.crashes,
                            &self.problems,
                            new_enabled,
                        );

                        // The reactor registers the shortcuts of active
                        // gadgets, so it runs once the switch is applied.
                        crate::best_effort::discard(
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
                                &self.failures,
                            );
                            if failed {
                                crate::best_effort::discard(
                                    self.shortcut_signal.try_send(()),
                                    "a full or closed channel means the signal is pending or moot",
                                );
                            }
                        }
                    }
                    SlotChange::Setting(key) => self.gadget.setting_changed(key, value.clone()),
                })
            }));
            self.follow_native_views();
            self.note_start();
            if let Err(payload) = outcome {
                crate::record!(
                    self.console.for_gadget(self.gadget.id()),
                    Error,
                    "gadget.setting";
                    "The gadget panicked while handling a settings change ({change:?}): {}",
                    crate::settings::dispatch::panic_message(payload.as_ref())
                );
            }
        });
    }
}

/// The flags of a slot the crash hook reads and sets.
struct CrashHookState {
    enabled: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    shutting_down: Arc<AtomicBool>,
}

/// What the host does when the gadget `id` reports that it crashed and
/// tore itself down. The gadget is switched off in the stored settings,
/// so it stays off after a restart, and the cause is kept for the
/// launcher notice and Settings. The stored switch is the user's choice;
/// a crash is the one case where the host writes it.
///
/// A gadget the user turned off meanwhile is already off: it crashed
/// while being switched off, and nothing is recorded. The echo of the
/// store write comes back through the slot as `Enabled(false)` and finds
/// the gadget off, so it calls no `disable()` on the torn-down instance.
fn crash_hook(
    id: String,
    state: CrashHookState,
    crashes: Arc<CrashNotes>,
    problems: Arc<ProblemNotes>,
    store: Arc<dyn SettingsStore>,
    shortcut_signal: mpsc::Sender<()>,
    console: Log,
) -> CrashHook {
    Arc::new(move |cause| {
        // The app is exiting: the switch stays as the user left it.
        if state.shutting_down.load(Ordering::SeqCst) {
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
        crashes.record(&id, cause);
        problems.clear(&id);

        // A failed save leaves the switch in memory only, which keeps the
        // gadget off for this run, so it is a warning. The save runs on the
        // thread that saw the crash, once per crash: for a scheduled task
        // that is a runtime worker whose guest call blocked it just the
        // same.
        let key = format!("enabled.{id}");
        store.set(&key, serde_json::Value::Bool(false));
        if let Err(error) = store.save() {
            crate::record!(
                console,
                Warn,
                "gadget.crash";
                "The switch of the crashed gadget could not be saved: {}",
                crate::error::Chain(&error)
            );
        }
        store.notify(&key);

        // The reactor registered this gadget's shortcuts at startup.
        crate::best_effort::discard(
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
    /// The host-managed `enabled.<id>` switch.
    Enabled,
    /// One of the gadget's own settings, by its key relative to
    /// `gadgets.<id>.`.
    Setting(String),
}

/// The gadget id a settings key belongs to and what it changes there;
/// `None` for keys outside the gadget namespaces. A gadget settings key
/// splits at the first dot after `gadgets.`, so the relative key may
/// itself contain dots.
fn route_setting_key(key: &str) -> Option<(&str, SlotChange)> {
    if let Some(gadget_id) = key.strip_prefix("enabled.") {
        return Some((gadget_id, SlotChange::Enabled));
    }
    let (gadget_id, setting_key) = key.strip_prefix("gadgets.")?.split_once('.')?;
    Some((gadget_id, SlotChange::Setting(setting_key.to_string())))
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
        if let Some(located) = crate::wasm::manifest::located(error) {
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
    entry_store: EntryStore,

    watched_keys: HashSet<String>,
    shortcut_signal_tx: mpsc::Sender<()>,
    shortcut_signal_rx: std::sync::Mutex<Option<mpsc::Receiver<()>>>,
    shortcut_problems: ShortcutProblems,
    /// The shortcuts of the last registration the host answered, by
    /// settings key. After a registration the host did not answer, it is
    /// what decides which keys kept their state.
    last_registered: std::sync::Mutex<BTreeMap<String, Shortcut>>,
    enable_failures: Arc<EnableFailures>,
    crash_notes: Arc<CrashNotes>,
    problem_notes: Arc<ProblemNotes>,
    status: Arc<StatusAnnouncer>,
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
async fn run_shortcut_reactor(
    host: Arc<GadgetHost>,
    services: Arc<dyn HostServices>,
    mut signals: mpsc::Receiver<()>,
) {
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
        let round_services = Arc::clone(&services);
        let round = crate::runtime::spawn_blocking(move || {
            round_host.register_all_shortcuts(&round_services)
        })
        .await;
        match round {
            Ok(Registration::Answered) => {}
            Ok(Registration::Unanswered) => retry_pending = !is_retry,
            Err(error) => crate::record!(
                host.console(),
                Warn,
                "shortcuts.register";
                "A shortcut registration failed: {error}"
            ),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Replaces the migration time limit on this thread.
    pub(crate) static MIGRATION_LIMIT:std::cell::Cell<Option<std::time::Duration>> =
        const { std::cell::Cell::new(None) };
}

/// How long a gadget's database migrations may run. A turn-off or a quit
/// cuts them between statements and inside a statement that loops, so this
/// holds nothing the user cannot stop, and a rebuild of a large database
/// gets its time.
const MIGRATION_TIME_LIMIT: std::time::Duration = crate::storage::LONG_SQL_TIME;

/// How long a gadget's database migrations may run, or a test's own limit.
fn migration_time_limit() -> std::time::Duration {
    #[cfg(test)]
    if let Some(limit) = MIGRATION_LIMIT.with(std::cell::Cell::get) {
        return limit;
    }
    MIGRATION_TIME_LIMIT
}

impl GadgetHost {
    pub fn new(store: Arc<dyn SettingsStore>, frecency: Arc<FrecencyStore>) -> Self {
        let (tx, rx) = mpsc::channel(1);
        Self {
            slots: Vec::new(),
            store,
            frecency,
            entry_store: EntryStore::new(),
            watched_keys: HashSet::new(),
            shortcut_signal_tx: tx,
            shortcut_signal_rx: std::sync::Mutex::new(Some(rx)),
            shortcut_problems: ShortcutProblems::default(),
            last_registered: std::sync::Mutex::default(),
            enable_failures: Arc::new(EnableFailures::default()),
            crash_notes: Arc::new(CrashNotes::default()),
            problem_notes: Arc::new(ProblemNotes::default()),
            status: Arc::new(StatusAnnouncer::default()),
            refresh: RefreshHub::new(),
            inline: std::sync::Mutex::default(),
            next_inline_serial: std::sync::atomic::AtomicU64::new(1),
            next_search_sequence: AtomicU64::new(0),
            notes: GadgetNotes::new(Arc::new(crate::wasm::runtime::clock::SystemClock)),
            bundled_dev_ids: BundledDevIds::default(),
            load_failures: Vec::new(),
            console: Collector::new(false).log(),
        }
    }

    /// Write the host's records through `console`, the handle of the
    /// process's collector.
    pub(crate) fn console(&self) -> &Log {
        &self.console
    }

    // =========================================================
    // Inline views
    // =========================================================

    /// The ids of the development gadgets that ship with the app. A gadget
    /// of the development root counts as bundled when its id is listed.
    pub(crate) fn set_bundled_dev_ids(&self, ids: Vec<String>) {
        *self
            .bundled_dev_ids
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = ids;
    }

    #[cfg(test)]
    pub(crate) fn bundled_dev_ids(&self) -> Vec<String> {
        self.bundled_dev_ids
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    #[cfg(test)]
    fn set_notes_clock(&mut self, clock: Arc<dyn crate::wasm::runtime::clock::Clock>) {
        self.notes = GadgetNotes::new(clock);
    }

    /// Whether `gadget_id` ships with the app, as its slot says.
    fn is_bundled(&self, gadget_id: &str) -> bool {
        self.slots
            .iter()
            .find(|slot| slot.gadget.id() == gadget_id)
            .is_some_and(GadgetSlot::is_bundled)
    }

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
        source: &str,
        answer: InlineAnswer,
        refreshed: bool,
        sink: &dyn ResultSink,
    ) -> bool {
        let mut closed = false;
        let offer = match answer {
            InlineAnswer::None => None,
            InlineAnswer::Offer(offer) => Some(*offer),
            InlineAnswer::Refused(reason) => {
                if let Some(note) = self.notes.note(source, &reason) {
                    closed |= sink
                        .send(SearchMessage::Note {
                            gadget: note.gadget,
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
        let offer = offer.filter(|_| {
            self.slots
                .iter()
                .any(|slot| slot.gadget.id() == source && slot.is_active())
        });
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
    pub(crate) fn withdraw_inline(&self, gadget_id: &str) {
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
        SearchOrder::Host {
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
        gadget_id: &str,
        requests: &[crate::caps::CapRequest],
        ctx: &ProvisioningContext,
        source_path: Option<&std::path::Path>,
        console: &Log,
    ) -> anyhow::Result<Arc<crate::caps::ProvisionedCaps>> {
        use crate::caps::*;
        use crate::frecency::GadgetFrecency;
        use crate::paths::{GadgetPaths, PlatformPaths};
        use crate::settings::GadgetSettings;
        use anyhow::Context;
        use std::path::PathBuf;

        let mut caps = ProvisionedCaps {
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
            path_resolver: None,
        };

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

        let gadget_paths = if needs_paths {
            let home = ctx.services.home_dir().context("resolve home directory")?;
            let xdg_config = ctx
                .services
                .config_dir()
                .context("resolve config directory")?;
            let xdg_data = ctx.services.data_dir().context("resolve data directory")?;

            let app_data_dir = ctx
                .services
                .app_data_dir()
                .context("resolve app data directory")?;

            let gadget_data = app_data_dir.join("gadget-home").join(gadget_id);
            let gadget_archive = source_path.map(PathBuf::from).unwrap_or_default();

            Some(GadgetPaths {
                platform: Arc::new(PlatformPaths {
                    home,
                    xdg_config,
                    xdg_data,
                }),
                gadget_data,
                gadget_archive,
            })
        } else {
            None
        };

        for request in requests {
            match request {
                CapRequest::Opener { permissions } => {
                    caps.opener = Some(Arc::new(OpenerCap::from_services(
                        Arc::clone(&ctx.services),
                        OpenerPermissions {
                            schemes: permissions.schemes.clone(),
                            open_path: permissions.open_path,
                            reveal_path: permissions.reveal_path,
                        },
                    )));
                }
                CapRequest::Http { permissions } => {
                    caps.http = Some(Arc::new(HttpCap::from_permissions(permissions)));
                }
                CapRequest::Filesystem { permissions } => {
                    let paths = gadget_paths
                        .as_ref()
                        .expect("GadgetPaths built when Filesystem requested");
                    let fs_cap = FilesystemCap::new(&permissions.read_patterns, paths)
                        .context("compile filesystem patterns")?;
                    caps.filesystem = Some(Arc::new(fs_cap));
                }
                CapRequest::Command { permissions } => {
                    let paths = gadget_paths
                        .as_ref()
                        .expect("GadgetPaths built when Command requested");
                    let cmd_cap =
                        CommandCap::new(&permissions.rules, paths, paths.gadget_data.clone())
                            .context("compile command rules")?
                            .with_console(console.for_gadget(gadget_id));
                    caps.command = Some(Arc::new(cmd_cap));
                }
                CapRequest::SqlStorage { config } => {
                    let app_data_dir = ctx
                        .services
                        .app_data_dir()
                        .context("resolve app data directory for sql")?;
                    let db_path = app_data_dir
                        .join("gadget-home")
                        .join(gadget_id)
                        .join("sql")
                        .join("storage.sqlite3");
                    // The database is opened, and migrated, by each
                    // instance as the gadget starts, not here: provisioning
                    // runs for every installed gadget while the app starts,
                    // whether the gadget is on or off.
                    caps.sql_storage = Some(Arc::new(
                        SqlStorageCap::new(
                            db_path,
                            config.migrations.clone(),
                            migration_time_limit(),
                        )
                        .with_database_bound(config.max_bytes),
                    ));
                }
                CapRequest::Clipboard => {
                    let services = Arc::clone(&ctx.services);
                    let clipboard_writer =
                        Box::new(move |text: &str| services.write_clipboard(text));
                    caps.clipboard = Some(Arc::new(ClipboardCap::new(clipboard_writer)));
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
        gadget_id: &str,
        requests: Vec<crate::caps::CapRequest>,
        ctx: &ProvisioningContext,
        source_path: Option<&std::path::Path>,
        factory: F,
        source_kind: GadgetSourceKind,
    ) -> anyhow::Result<()>
    where
        G: Gadget + 'static,
        F: FnOnce(Arc<crate::caps::ProvisionedCaps>) -> anyhow::Result<G>,
    {
        let caps =
            Self::build_provisioned_caps(gadget_id, &requests, ctx, source_path, &self.console)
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
    pub fn gadget_sources(&self) -> std::collections::HashMap<String, GadgetSourceKind> {
        self.slots
            .iter()
            .map(|slot| (slot.gadget.id().to_string(), slot.source_kind))
            .collect()
    }

    /// The settings page of every gadget that declares one (ADR 77), by
    /// gadget id. Stable for the process, like `gadget_sources`.
    pub fn settings_pages(
        &self,
    ) -> std::collections::HashMap<String, crate::settings::page::SettingsPage> {
        settings_pages_of(&self.slots)
    }

    // =========================================================
    // Initialization
    // =========================================================

    /// Initialize settings, register shortcuts, enable gadgets,
    /// and spawn the shortcut reactor.
    ///
    /// Must be called exactly once after all gadgets are registered
    /// and before `app.manage()` stores the host.
    pub fn initialize_and_start(&mut self, ctx: ProvisioningContext) {
        // -------------------------------------------------------
        // Phase 1: Initialize gadget settings defaults (synchronous)
        // -------------------------------------------------------
        for slot in &self.slots {
            let id = slot.gadget.id();
            let prefix = format!("gadgets.{id}.");
            let current = SettingsInit::from_store(&self.store, &prefix);
            let initialized = slot.gadget.initialize_settings(current);
            initialized.apply(&self.store, &prefix);

            let sink: Arc<dyn GadgetEffectSink> = Arc::new(ServicesSink {
                services: Arc::clone(&ctx.services),
                problems: Arc::clone(&self.problem_notes),
                refresh: Arc::clone(&self.refresh),
                console: self.console.clone(),
            });
            if let Some(native) = &slot.native {
                native.set_sink(Arc::clone(&sink));
                native.set_link_opener(Arc::clone(&ctx.services));
            }
            slot.gadget.set_effect_sink(sink);

            // Host-managed enabled key: `enabled.<id>`.
            // Defaults to true if no value exists.
            let enabled_key = format!("enabled.{id}");
            if self.store.get(&enabled_key).is_none() {
                self.store.set(&enabled_key, serde_json::Value::Bool(true));
            }

            // Read the current enabled state and apply to the slot.
            let enabled = self
                .store
                .get(&enabled_key)
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            slot.enabled.store(enabled, Ordering::Relaxed);
        }

        // -------------------------------------------------------
        // Collect watched keys for reactive re-registration
        // -------------------------------------------------------
        self.watched_keys.insert(LAUNCHER_SETTINGS_KEY.to_string());

        let mut keys_to_watch = Vec::new();
        for slot in &self.slots {
            let id = slot.gadget.id();

            // Watch the host-managed enabled key for shortcut reactor.
            keys_to_watch.push(format!("enabled.{id}"));

            // Watch shortcut keys so the reactor re-registers when
            // a user changes a shortcut binding.
            for s in slot.gadget.shortcuts() {
                keys_to_watch.push(format!("gadgets.{id}.{}", s.settings_key));
            }
        }
        self.watched_keys.extend(keys_to_watch);

        // -------------------------------------------------------
        // Register initial shortcuts
        // -------------------------------------------------------
        self.register_all_shortcuts(&ctx.services);

        // -------------------------------------------------------
        // Phase 2: announce failures
        //
        // The kept enable failures and crash notes tell the app when
        // they change. The gadgets themselves start in `start_gadgets`,
        // once the host is shared.
        // -------------------------------------------------------
        let services = Arc::clone(&ctx.services);
        self.enable_failures
            .set_on_change(move || services.emit(HostEvent::GadgetStatusChanged));
        let services = Arc::clone(&ctx.services);
        self.crash_notes
            .set_on_change(move || services.emit(HostEvent::GadgetStatusChanged));
        let services = Arc::clone(&ctx.services);
        self.problem_notes
            .set_on_change(move || services.emit(HostEvent::GadgetStatusChanged));
        let services = Arc::clone(&ctx.services);
        self.status
            .set_on_change(move || services.emit(HostEvent::GadgetStatusChanged));
    }

    /// The search that owns `sink` is over: its handle was dropped. A
    /// gadget's refresh no longer reaches the sink.
    pub fn end_search(&self, sink: &Arc<dyn ResultSink>) {
        self.refresh.end(sink);
    }

    /// Runs `gadget_id`'s search again for the search on screen and sends
    /// the answer as `Refreshed`. Dropped when the gadget was not asked in
    /// that search, is off, or the search has moved on.
    pub(crate) async fn refresh_run(&self, gadget_id: &str) {
        let Some((search, searched)) = self.refresh.ticket(gadget_id) else {
            crate::record!(
                self.console.for_gadget(gadget_id),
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
            .slots
            .iter()
            .find(|slot| slot.gadget.id() == gadget_id && slot.is_active())
            .map(|slot| Arc::clone(&slot.gadget))
        else {
            return;
        };

        let prefix_mode = searched.prefix.is_some();
        let Searched { query, prefix } = searched;
        let order = self.search_order(generation);
        let response = tokio::task::spawn_blocking(move || {
            gadget.search_ordered(&query, prefix.as_deref(), order)
        })
        .await
        .expect("refresh search task not panicked");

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
            let mut entries = process_gadget_response(response, gadget_id);
            self.frecency.apply_scores(gadget_id, &mut entries);
            if prefix_mode {
                entries.sort_by_key(|entry| std::cmp::Reverse(entry.inner.score));
            } else {
                entries.sort_by(|a, b| a.cmp_sort_key(b));
            }
            self.store_sourced_entries(generation, &entries);
            closed |= search
                .sink
                .send(SearchMessage::Refreshed {
                    source: gadget_id.to_owned(),
                    entries,
                })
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
    pub fn prefixes(&self, id: &str) -> Vec<PrefixClaim> {
        prefix_claims(&self.slots, id)
    }

    /// What running gadgets reported as wrong, keyed by gadget id. Read by
    /// the Settings gadget pages.
    pub fn problems(&self) -> std::collections::BTreeMap<String, String> {
        self.problem_notes.snapshot()
    }

    /// What the host has to say about each gadget, by gadget id, in the
    /// order of the notes' kinds. Read by the Settings gadget pages.
    pub fn host_notes(
        &self,
    ) -> std::collections::BTreeMap<String, Vec<crate::gadget_status::HostNote>> {
        self.problem_notes.host_notes()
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
        let runtime = crate::runtime::handle();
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

    /// Spawn the shortcut reactor task. Called once after the host
    /// is wrapped in `Arc`, so we can
    /// pass `Arc<GadgetHost>` into the async task.
    pub fn start_shortcut_reactor(self: &Arc<Self>, services: Arc<dyn HostServices>) {
        let rx = self
            .shortcut_signal_rx
            .lock()
            .expect("shortcut_signal_rx not poisoned")
            .take()
            .expect("start_shortcut_reactor called exactly once");

        crate::runtime::spawn(run_shortcut_reactor(Arc::clone(self), services, rx));
    }

    /// Check whether a settings key change should trigger shortcut
    /// re-registration.
    pub fn is_key_watched(&self, key: &str) -> bool {
        self.watched_keys.contains(key)
    }

    /// Signal the reactor to re-register shortcuts. Non-blocking;
    /// drops the signal if the channel is full (coalescing).
    pub fn notify_shortcut_change(&self) {
        crate::best_effort::discard(
            self.shortcut_signal_tx.try_send(()),
            "a full or closed channel means the signal is pending or moot",
        );
    }

    // =========================================================
    // Shortcut Registration
    // =========================================================

    /// Why shortcuts from the latest registration are not active,
    /// keyed by settings key. Read by the Settings shortcut rows.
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

    /// Why gadgets that are turned on failed to start, keyed by gadget
    /// id. Read by the Settings gadget switches.
    pub fn enable_failures(&self) -> std::collections::BTreeMap<String, String> {
        self.enable_failures.snapshot()
    }

    fn slot_links(&self) -> SlotLinks {
        SlotLinks {
            failures: Arc::clone(&self.enable_failures),
            crashes: Arc::clone(&self.crash_notes),
            problems: Arc::clone(&self.problem_notes),
            status: Arc::clone(&self.status),
            store: Arc::clone(&self.store),
            shortcut_signal: self.shortcut_signal_tx.clone(),
            bundled_dev_ids: Arc::clone(&self.bundled_dev_ids),
            refresh: Arc::clone(&self.refresh),
        }
    }

    /// Why gadgets that crashed were turned off, keyed by gadget id.
    /// Read by the launcher notice and the Settings gadget switches.
    pub fn crashes(&self) -> std::collections::BTreeMap<String, String> {
        self.crash_notes.snapshot()
    }

    /// Start a gadget that failed to start again, the way switching it
    /// on does (`retry_with`). Blocks while `enable()` runs, unless
    /// another change to the gadget is being delivered: then it returns
    /// at once, and that delivery starts the gadget once it is done.
    pub fn retry_enable(&self, gadget_id: &str) -> anyhow::Result<()> {
        if !self.slots.iter().any(|s| s.gadget.id() == gadget_id) {
            anyhow::bail!("unknown gadget source: {gadget_id}");
        }
        let key = format!("enabled.{gadget_id}");
        retry_with(
            || self.store.get(&key),
            |on| self.handle_setting_changed(&key, serde_json::Value::Bool(on)),
        )
    }

    fn register_all_shortcuts(&self, services: &Arc<dyn HostServices>) -> Registration {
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
                let press_services = Arc::clone(services);
                let press_console = self.console.clone();
                let press_problems = Arc::clone(&self.problem_notes);
                let press_refresh = Arc::clone(&self.refresh);
                ShortcutRegistration {
                    settings_key,
                    shortcut,
                    on_press: Arc::new(move || {
                        dispatch_shortcut(
                            &*press_services,
                            &press_problems,
                            &press_refresh,
                            &press_console,
                            &target,
                        )
                    }),
                }
            })
            .collect();

        let outcome = match services.register_shortcuts(registrations) {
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
                crate::record!(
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
            crate::record!(
                self.console,
                Warn,
                "shortcuts.register",
                key = settings_key;
                "Shortcut {settings_key} is not registered: {problem:?}"
            );
        }
        self.shortcut_problems.replace(problems);
        services.emit(HostEvent::ShortcutProblemsChanged);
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
            settings_key: LAUNCHER_SETTINGS_KEY.to_string(),
            label: LAUNCHER_SHORTCUT_LABEL.to_string(),
            combo: self.stored_combo(LAUNCHER_SETTINGS_KEY),
            target: ShortcutTarget::Launcher,
        }];

        for slot in self.slots.iter().filter(|slot| slot.is_active()) {
            let gadget_id = slot.gadget.id().to_string();
            for decl in slot.gadget.shortcuts() {
                let settings_key = format!("gadgets.{gadget_id}.{}", decl.settings_key);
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
            crate::best_effort::discard(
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
            crate::best_effort::discard(
                on_results.send(SearchMessage::Done),
                "the receiver may be gone",
            );
            return;
        }

        if let Some((gadget, prefix)) = find_prefix_match(&self.slots, query) {
            // Note: prefix match already checked is_active() internally
            let stripped = query[prefix.len()..].to_string();
            let source = gadget.id().to_string();
            let prefix_owned = prefix;
            let gadget = Arc::clone(gadget);

            let prefix_for_search = prefix_owned.clone();
            // Held until the batch is sent, so a refresh of this gadget
            // cannot overtake it.
            let keystroke = self.refresh.keystroke(&source);
            let searched_text = stripped.clone();
            let order = self.search_order(generation);
            let response = tokio::task::spawn_blocking(move || {
                gadget.search_ordered(&stripped, Some(&prefix_for_search), order)
            })
            .await
            .expect("prefix search task not panicked");

            let mut entries = Vec::new();
            let mut inline = InlineAnswer::None;

            if let Some(mut response) = response {
                inline = take_inline(&mut response);
                entries.extend(process_gadget_response(response, &source));

                // Exactly one gadget responds in prefix mode,
                // so a stable score-descending sort preserves
                // the gadget's intended ordering for equal-
                // score items. The `cmp_sort_key` tiebreaker
                // used on the merging path (`entry.id ASC`)
                // would overwrite that intent.
                self.frecency.apply_scores(&source, &mut entries);
                entries.sort_by_key(|entry| std::cmp::Reverse(entry.inner.score));
            }

            self.store_sourced_entries(generation, &entries);

            crate::best_effort::discard(
                on_results.send(SearchMessage::SearchResults {
                    source: ResultSource::Gadget { id: source.clone() },
                    entries,
                    matched_prefix: Some(prefix_owned.clone()),
                }),
                "the receiver may be gone",
            );
            // A closed sink means the receiver is gone; the search ends
            // with this answer anyway.
            self.update_inline(generation, &source, inline, false, on_results);
            self.refresh
                .record(generation, &source, &searched_text, Some(&prefix_owned));
            drop(keystroke);
            self.finish_inline(generation, on_results);
            crate::best_effort::discard(
                on_results.send(SearchMessage::Done),
                "the receiver may be gone",
            );
            return;
        }

        // =======================================================
        // No prefix: catalog search + concurrent query gadgets.
        // =======================================================

        // Phase 1: catalog search (sync, CPU-bound). Send results
        // to the launcher immediately.
        let gadgets: Vec<Arc<dyn Gadget>> = self
            .slots
            .iter()
            .filter(|s| s.is_active())
            .map(|s| Arc::clone(&s.gadget))
            .collect();
        let frecency = self.frecency.clone();
        let query_owned = query.to_string();

        let catalog_results = tokio::task::spawn_blocking({
            let query = query_owned.clone();
            let frecency = frecency.clone();
            move || Self::search_catalogs_static(&gadgets, &frecency, &query)
        })
        .await
        .expect("catalog search task not panicked");

        // Always emit — the launcher uses the catalog batch as
        // the canonical "new generation, recompute" signal, so
        // an empty catalog must still cross the wire.
        self.store_sourced_entries(generation, &catalog_results);
        crate::best_effort::discard(
            on_results.send(SearchMessage::SearchResults {
                source: ResultSource::Catalog,
                entries: catalog_results,
                matched_prefix: None,
            }),
            "the receiver may be gone",
        );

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
            if !slot.is_active() {
                continue;
            }

            let source = slot.gadget.id().to_string();
            keystrokes.insert(source.clone(), self.refresh.keystroke(&source));
            let gadget = Arc::clone(&slot.gadget);
            let query = query_owned.clone();
            let may_offer = gadget.may_offer_inline();
            inline_pending += usize::from(may_offer);

            let order = self.search_order(generation);
            join_set.spawn_blocking(move || {
                (
                    source,
                    may_offer,
                    gadget.search_ordered(&query, None, order),
                )
            });
        }
        if inline_pending == 0 {
            self.finish_inline(generation, on_results);
        }

        // Drain the JoinSet — each completed task yields one
        // gadget's results, preserving incremental delivery.
        while let Some(result) = join_set.join_next().await {
            let (source, may_offer, response) = result.expect("query search task not panicked");
            // Recorded whatever it answered: a gadget that skipped the search
            // (busy or starting) answers nothing and asks for this search
            // again once it can answer.
            self.refresh.record(generation, &source, query, None);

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
                let mut entries = process_gadget_response(response, &source);

                self.frecency.apply_scores(&source, &mut entries);
                entries.sort_by(|a, b| a.cmp_sort_key(b));

                self.store_sourced_entries(generation, &entries);

                // Always emit; a gadget going from results to empty
                // relies on this message to evict its prior entries.
                crate::best_effort::discard(
                    on_results.send(SearchMessage::SearchResults {
                        source: ResultSource::Gadget { id: source.clone() },
                        entries,
                        matched_prefix: None,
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
        crate::best_effort::discard(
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

    /// Insert all entries from a `SourcedEntry` slice into the
    /// entry store, grouped by their `source` field. `generation`
    /// is the search that produced them.
    fn store_sourced_entries(&self, generation: SearchGeneration, entries: &[SourcedEntry]) {
        for entry in entries {
            self.entry_store.insert(
                generation,
                &entry.source,
                std::slice::from_ref(&entry.inner),
            );
        }
    }

    /// Where `query` goes: plain, behind a gadget's search prefix, or
    /// behind a view prefix. In memory, no gadget is called.
    pub fn route(&self, query: &str) -> Route {
        route_of(&self.slots, query)
    }

    /// The prefix `gadget`'s view `view` declares, while the gadget runs.
    /// Whether it routes to the view is `route`'s to say: another gadget
    /// may hold the same prefix.
    pub fn view_prefix(&self, gadget: &str, view: &str) -> Option<String> {
        let slot = self
            .slots
            .iter()
            .find(|slot| slot.gadget.id() == gadget && slot.is_active())?;
        slot.views()
            .iter()
            .find(|info| info.name == view)
            .and_then(|info| info.prefix.clone())
    }

    /// The sessions of the running gadget `gadget`.
    fn sessions_of(&self, gadget: &str) -> Option<Arc<dyn crate::views::ViewSessions>> {
        let slot = self
            .slots
            .iter()
            .find(|slot| slot.gadget.id() == gadget && slot.is_active())?;
        slot.view_sessions()
    }

    /// Open the view `request.view` of `gadget`. Its messages go to `sink`.
    /// In memory: the gadget's lane runs the guest call.
    pub fn open_view(
        &self,
        gadget: &str,
        request: crate::views::OpenView,
        sink: crate::views::ViewSink,
    ) -> Result<crate::views::SessionId, crate::views::OpenRefused> {
        use crate::views::OpenRefused;
        let slot = self
            .slots
            .iter()
            .find(|slot| slot.gadget.id() == gadget && slot.is_active())
            .ok_or(OpenRefused::Closed)?;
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
        gadget: &str,
        session: crate::views::SessionId,
        event: crate::views::UiEvent,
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
        gadget: &str,
        session: crate::views::SessionId,
        version: u64,
        path: &str,
        slot: Slot,
        stamp: UserStamp,
    ) -> bool {
        let Some(sessions) = self.sessions_of(gadget) else {
            return false;
        };
        let Some(activated) = sessions.activate(session, version, path, slot.into(), stamp) else {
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
            let gadget = gadget.to_owned();
            crate::runtime::spawn_blocking(move || frecency.record(&gadget, &key));
        }
        true
    }

    /// The launcher painted `gadget`'s session tree `version`.
    pub fn report_view_painted(
        &self,
        gadget: &str,
        session: crate::views::SessionId,
        version: u64,
    ) {
        if let Some(sessions) = self.sessions_of(gadget) {
            sessions.report_painted(session, version);
        }
    }

    /// The launcher shows `window` of `gadget`'s session's collection, as
    /// [`crate::views::ViewSessions::want_window`] takes it.
    pub fn want_view_window(
        &self,
        gadget: &str,
        session: crate::views::SessionId,
        window: crate::views::CollectionWindow,
    ) {
        if let Some(sessions) = self.sessions_of(gadget) {
            sessions.want_window(session, window);
        }
    }

    /// Open the markdown link at `path` of `gadget`'s session tree
    /// `version`, as the user asked at `stamp`. What it opens, or why not.
    pub fn open_view_link(
        &self,
        gadget: &str,
        session: crate::views::SessionId,
        version: u64,
        path: &str,
        stamp: UserStamp,
    ) -> Result<torchsnap_gadget_ui::link::ValidLink, crate::views::LinkRefused> {
        self.sessions_of(gadget)
            .ok_or(crate::views::LinkRefused::NotOpen)?
            .open_link(session, version, path, stamp)
    }

    /// End `gadget`'s session.
    pub fn close_view(&self, gadget: &str, session: crate::views::SessionId) {
        if let Some(sessions) = self.sessions_of(gadget) {
            sessions.close(session);
        }
    }

    /// Catalog search as a static method so it can run on
    /// `spawn_blocking` without borrowing `&self`.
    ///
    /// Calls `entries()` on every gadget. A native gadget returns its
    /// list, a WASM gadget the list it published last, without a call
    /// into the guest; query-only gadgets return the default empty vec.
    fn search_catalogs_static(
        gadgets: &[Arc<dyn Gadget>],
        frecency: &FrecencyStore,
        query: &str,
    ) -> Vec<SourcedEntry> {
        // `prefer_prefix` biases scoring toward matches that
        // start near the beginning of the haystack — the
        // autocompletion feel we want everywhere the user is
        // typing to narrow down a known title.
        let mut config = Config::DEFAULT;
        config.prefer_prefix = true;
        let mut matcher = Matcher::new(config);
        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);

        let mut results = Vec::new();
        let mut char_buf = Vec::new();
        let mut title_indices = Vec::new();

        for gadget in gadgets {
            // Disabled gadgets are already filtered out by the caller.
            let source = gadget.id().to_string();

            // Track where this gadget's results start so we can
            // apply frecency scores to just this slice afterwards.
            let gadget_start = results.len();

            for entry in gadget.entries() {
                title_indices.clear();
                let title_haystack = Utf32Str::new(&entry.title, &mut char_buf);
                let title_score = pattern.indices(title_haystack, &mut matcher, &mut title_indices);

                let score = match title_score {
                    Some(s) => Some(s),
                    None if !entry.keywords.is_empty() => {
                        let combined = format!("{} {}", entry.title, entry.keywords.join(" "));
                        let combined_haystack = Utf32Str::new(&combined, &mut char_buf);
                        pattern.score(combined_haystack, &mut matcher)
                    }
                    None => None,
                };

                if let Some(score) = score {
                    title_indices.sort_unstable();
                    title_indices.dedup();

                    let title_positions =
                        Utf16Positions::from_graphemes(title_indices.clone(), &entry.title);

                    results.push(SourcedEntry::new(
                        source.clone(),
                        ScoredEntry {
                            id: entry.id,
                            title: entry.title,
                            subtitle: entry.subtitle,
                            icon: entry.icon,
                            score,
                            title_positions,
                            subtitle_positions: Utf16Positions::empty(),
                            actions: entry.actions,
                        },
                    ));
                }
            }

            // Apply frecency bonuses to this gadget's results.
            frecency.apply_scores(&source, &mut results[gadget_start..]);
        }

        // Sort catalog results by the deterministic composite key
        // before sending to the launcher.
        results.sort_by(|a, b| a.cmp_sort_key(b));

        results
    }

    // =========================================================
    // Execute / Message Routing
    // =========================================================

    /// Run the action in `slot` of the entry `entry_id`: hand its
    /// command to the gadget that owns the entry.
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
        source: &str,
        entry_id: &str,
        slot: Slot,
        stamp: Option<UserStamp>,
        services: &dyn HostServices,
    ) -> anyhow::Result<Vec<Effect>> {
        let command = match resolve_and_record_use(
            &self.entry_store,
            &self.frecency,
            source,
            entry_id,
            slot,
        ) {
            Ok(command) => {
                if slot != Slot::OpenSettings && !records_use(entry_id) {
                    crate::record!(
                        self.console.for_gadget(source),
                        Warn,
                        "gadget.execute",
                        entry = entry_id;
                        "Entry '{entry_id}' of {source} is not recorded for frecency: the prefix `view:` of a key is reserved for the items of views"
                    );
                }
                command
            }
            Err(Unresolved::UnknownEntry) => {
                crate::record!(
                    self.console.for_gadget(source),
                    Error,
                    "gadget.execute",
                    entry = entry_id;
                    "Entry '{entry_id}' of {source} is not in the entry store (bug: the UI should only execute entries from the current search)"
                );
                return Ok(Vec::new());
            }
            Err(Unresolved::EmptySlot) => {
                crate::record!(
                    self.console.for_gadget(source),
                    Error,
                    "gadget.execute",
                    entry = entry_id;
                    "Entry '{entry_id}' of {source} has no action in slot {slot:?} (bug: the UI should only offer filled slots)"
                );
                return Ok(Vec::new());
            }
        };

        self.run_command(source, &command, stamp, services)
    }

    /// Hand `command` to `source`'s gadget and apply what it answers.
    fn run_command(
        &self,
        source: &str,
        command: &str,
        stamp: Option<UserStamp>,
        services: &dyn HostServices,
    ) -> anyhow::Result<Vec<Effect>> {
        let gadget_slot = find_dispatch_target(&self.slots, source)?;
        let outcome = gadget_slot.gadget.execute_stamped(command, stamp)?;
        apply_host_effect(services, outcome.host);
        // The host's share leaves the launcher nothing to show.
        let mut effects = outcome.effects;
        if outcome.host.is_some() {
            effects.push(Effect::Dismiss);
        }
        Ok(apply_effects(
            services,
            &self.problem_notes,
            &self.refresh,
            &self.console,
            source,
            EntryPoint::Result,
            effects,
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
        source: &str,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: Option<UserStamp>,
        services: &dyn HostServices,
    ) -> anyhow::Result<Vec<Effect>> {
        let command = match self.entry_store.inline_command(source, key, serial, slot) {
            Ok(command) => command,
            Err(InlineUnresolved::Stale) => {
                crate::record!(
                    self.console.for_gadget(source),
                    Debug,
                    "gadget.execute",
                    entry = key;
                    "The inline view '{key}' of {source} is not the one on screen any more, nothing ran"
                );
                return Ok(Vec::new());
            }
            Err(InlineUnresolved::EmptySlot) => {
                crate::record!(
                    self.console.for_gadget(source),
                    Error,
                    "gadget.execute",
                    entry = key;
                    "The inline view '{key}' of {source} has no action in slot {slot:?} (bug: the UI should only offer filled slots)"
                );
                return Ok(Vec::new());
            }
        };
        self.run_command(source, &command, stamp, services)
    }

    /// The rows of a stats item of `source`'s settings page.
    pub fn stats(&self, source: &str, item: &str) -> anyhow::Result<Vec<crate::gadgets::StatLine>> {
        find_dispatch_target(&self.slots, source)?
            .gadget
            .stats(item)
    }

    /// Runs an action item of `source`'s settings page.
    pub fn settings_action(
        &self,
        source: &str,
        item: &str,
    ) -> anyhow::Result<crate::gadgets::SettingsActionReply> {
        find_dispatch_target(&self.slots, source)?
            .gadget
            .settings_action(item)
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
    /// Called by the settings dispatcher (`settings/dispatch.rs`).
    /// Both paths go through the gadget's `CoalescingDispatcher`
    /// for serialization and dedup.
    pub fn handle_setting_changed(&self, key: &str, value: serde_json::Value) {
        deliver_setting_change(&self.slots, key, value);
    }
}

/// How long switching a native gadget off waits for a running call of its
/// views.
const NATIVE_VIEWS_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Disable every gadget for the exit of the app.
///
/// Every slot stops taking changes first, so nothing starts while the
/// others are disabled. A gadget with a `disable()` to run is waited for:
/// the lock is held by the `enable()` still in flight, which then finishes
/// before `disable()` runs. A gadget that is not running has nothing to
/// disable, and one without a `disable()` is not waited for.
///
/// A panic of one gadget is caught and recorded, and the quit goes on with
/// the rest: left to unwind, it would skip the `disable()` of every gadget
/// after it.
fn disable_slots(slots: &[GadgetSlot]) {
    disable_slots_within(slots, QUIT_WAIT);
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
        if slot.gadget.has_disable() {
            quit_call(slot, "begin_shutdown", || slot.gadget.begin_shutdown());
        }
    }
    let deadline = std::time::Instant::now() + quit_wait;
    // `running` is cleared before `disable_by` starts, so the gadget being
    // disabled is marked here for as long as that call lasts.
    let disabling: Vec<AtomicBool> = slots.iter().map(|_| AtomicBool::new(false)).collect();
    let disabling = &disabling;
    std::thread::scope(|scope| {
        // The gadgets are waited for one after another, so a gadget that
        // ignores the deadline would hold the cut of the next one back by
        // its whole abort window. The watchdog cuts every call that still
        // runs at the deadline, so those windows overlap. The quit ends
        // its wait early by dropping `quit_done`.
        let (quit_done, quit_over) = std::sync::mpsc::channel::<()>();
        scope.spawn(move || {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if quit_over.recv_timeout(left) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                for (slot, disabling) in slots.iter().zip(disabling) {
                    let alive =
                        slot.running.load(Ordering::SeqCst) || disabling.load(Ordering::SeqCst);
                    if slot.gadget.has_disable() && alive {
                        slot.gadget.abort_calls();
                    }
                }
            }
        });
        for (slot, disabling) in slots.iter().zip(disabling) {
            let mut views_idle = true;
            quit_call(slot, "close the views", || {
                views_idle = slot.stop_native_views(deadline);
            });
            // A view's call that still runs keeps the gadget's `disable`
            // from running beside it.
            if !slot.gadget.has_disable() || !views_idle {
                continue;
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
        drop(quit_done);
    });
}

/// Run one call of the quit into `slot`'s gadget, and record a panic of it
/// on the gadget's console instead of letting it unwind.
fn quit_call(slot: &GadgetSlot, call: &str, work: impl FnOnce()) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::panics::recovering(work)
    }));
    if let Err(payload) = outcome {
        crate::record!(
            slot.console.for_gadget(slot.gadget.id()),
            Error,
            "gadget.disable";
            "The gadget panicked in {call}() while the app quit: {}",
            crate::settings::dispatch::panic_message(payload.as_ref())
        );
    }
}

/// How long a quitting app waits for the calls gadgets still run before it
/// cuts them.
const QUIT_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Hand a settings change to the slot of the gadget its key belongs
/// to; keys of no registered gadget are ignored.
fn deliver_setting_change(slots: &[GadgetSlot], key: &str, value: serde_json::Value) {
    let Some((gadget_id, change)) = route_setting_key(key) else {
        return;
    };
    let Some(slot) = slots.iter().find(|s| s.gadget.id() == gadget_id) else {
        return;
    };
    slot.submit(change, value);
}

// =========================================================
// Execute Helpers (standalone for testability)
// =========================================================

/// Why an execute request found no command to run.
#[derive(Debug, PartialEq, Eq)]
enum Unresolved {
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
    activated: &crate::views::Activated,
    slot: Slot,
    records: bool,
) -> Option<String> {
    if !records || slot == Slot::OpenSettings {
        return None;
    }
    let key = activated.item_key.as_ref()?;
    Some(format!("view:{}:{key}", activated.view))
}

/// Whether a use of the result row `entry_id` is recorded. The prefix
/// `view:` belongs to the items of views, which are recorded as
/// `view:<view>:<key>`, so a row whose key starts with it would count for
/// the item of a view of that name.
fn records_use(entry_id: &str) -> bool {
    !crate::frecency::is_view_item(entry_id)
}

/// Resolve the command in `slot` of the stored entry and record the
/// selection for frecency. Recording happens before the gadget runs
/// the command, so a use counts even when the action fails. An
/// unresolved action ran nothing, and opening an entry's settings
/// inspects it rather than using it, so neither is recorded.
fn resolve_and_record_use(
    store: &EntryStore,
    frecency: &FrecencyStore,
    source: &str,
    entry_id: &str,
    slot: Slot,
) -> Result<String, Unresolved> {
    let command = resolve_command(store, source, entry_id, slot)?;
    if slot != Slot::OpenSettings && records_use(entry_id) {
        frecency.record(source, entry_id);
    }
    Ok(command)
}

/// The command of the action in `slot` of the stored entry.
fn resolve_command(
    store: &EntryStore,
    source: &str,
    entry_id: &str,
    slot: Slot,
) -> Result<String, Unresolved> {
    let entry = store
        .get(source, entry_id)
        .ok_or(Unresolved::UnknownEntry)?;
    entry
        .actions
        .get(slot)
        .map(|action| action.command.clone())
        .ok_or(Unresolved::EmptySlot)
}

// =========================================================
// Search Helpers (standalone for testability)
// =========================================================

/// The rows of a `GadgetResponse`, each tagged with the gadget that
/// answered.
fn process_gadget_response(response: GadgetResponse, source: &str) -> Vec<SourcedEntry> {
    match response {
        GadgetResponse::Results(results) => results,
        GadgetResponse::WithInline { results, .. } => results.unwrap_or_default(),
    }
    .into_iter()
    .map(|r| SourcedEntry::new(source.to_string(), r))
    .collect()
}

/// Where a query goes: to every gadget, or behind a prefix to one gadget's
/// `search` or to one of its views.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// No prefix matched: every active gadget is asked.
    Plain,
    /// Behind `prefix`, the gadget's `search` answers alone.
    Search { gadget: String, prefix: String },
    /// Behind `prefix`, the launcher shows the gadget's view `view`, and
    /// no gadget's `search` runs.
    View {
        gadget: String,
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
            gadget: slots[owner].gadget.id().to_owned(),
            prefix,
        },
        Some((owner, prefix, PrefixTarget::View(view))) => Route::View {
            gadget: slots[owner].gadget.id().to_owned(),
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
fn prefix_claims(slots: &[GadgetSlot], id: &str) -> Vec<PrefixClaim> {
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
                .map(|&(owner, _)| slots[owner].gadget.id().to_owned()),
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
    source: &str,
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

// =========================================================
// Tests
// =========================================================

fn settings_pages_of(
    slots: &[GadgetSlot],
) -> std::collections::HashMap<String, crate::settings::page::SettingsPage> {
    slots
        .iter()
        .filter_map(|slot| {
            slot.gadget
                .settings_page()
                .map(|page| (slot.gadget.id().to_string(), page))
        })
        .collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::commands::types::{Action, CatalogEntry, EntryActions, NativeOutcome};
    use crate::gadget_install::store::MemorySettings;
    use crate::gadgets::ErasedSearch;
    use global_hotkey::hotkey::HotKey as Shortcut;

    // ---- LoadFailure -----------------------------------------

    #[test]
    fn a_load_failure_reason_is_the_root_cause_not_the_loader_steps() {
        let error = anyhow::anyhow!("manifest.toml is not valid")
            .context("read the manifest")
            .context("build the gadget");

        let failure = LoadFailure::new("Weather".to_owned(), None, error);

        assert_eq!(failure.reason(), "manifest.toml is not valid");
    }

    #[test]
    fn a_load_failure_reason_is_one_trimmed_line() {
        let error = anyhow::anyhow!("  TOML parse error at line 1\n  | broken\n");

        let failure = LoadFailure::new("Weather".to_owned(), None, error);

        assert_eq!(failure.reason(), "TOML parse error at line 1");
    }

    #[test]
    fn a_load_failure_reason_of_an_empty_message_is_empty() {
        let failure = LoadFailure::new("Weather".to_owned(), None, anyhow::anyhow!(""));

        assert_eq!(failure.reason(), "");
    }

    #[test]
    fn a_load_failure_keeps_the_whole_chain_and_the_typed_cause() {
        let io = std::io::Error::new(std::io::ErrorKind::NotFound, "no such file");
        let error = anyhow::Error::new(io).context("open the archive");

        let failure = LoadFailure::new("notes.tsgadget".to_owned(), None, error);

        assert_eq!(failure.error.to_string(), "open the archive: no such file");
        assert!(crate::error::find_source::<std::io::Error>(&**failure.error).is_some());
    }

    // -------------------------------------------------------
    // Mock Gadget
    //
    // Configurable stub implementing `Gadget` for unit tests.
    // Each field controls a specific trait method's return
    // value. Defaults produce an empty, enabled, prefix-free
    // gadget.
    // -------------------------------------------------------

    pub(super) struct MockGadget {
        id: String,
        enabled: bool,
        prefixes: Vec<String>,
        views: Vec<torchsnap_gadget_ui::ViewInfo>,
        searches: std::sync::atomic::AtomicUsize,
        catalog_entries: Vec<CatalogEntry>,
        search_response: Option<GadgetResponse>,
        may_offer_inline: bool,
        execute_response: NativeOutcome,
        settings_page: Option<crate::settings::page::SettingsPage>,
    }

    impl MockGadget {
        pub(super) fn new(id: &str) -> Self {
            Self {
                id: id.to_string(),
                enabled: true,
                prefixes: vec![],
                views: vec![],
                searches: std::sync::atomic::AtomicUsize::new(0),
                catalog_entries: vec![],
                search_response: None,
                may_offer_inline: false,
                execute_response: NativeOutcome::none(),
                settings_page: None,
            }
        }

        fn with_settings_page(mut self, page: crate::settings::page::SettingsPage) -> Self {
            self.settings_page = Some(page);
            self
        }

        pub(super) fn with_prefixes(mut self, prefixes: &[&str]) -> Self {
            self.prefixes = prefixes.iter().map(|s| s.to_string()).collect();
            self
        }

        /// Views by name and prefix, as the gadget would describe them.
        pub(super) fn with_views(mut self, views: &[(&str, Option<&str>)]) -> Self {
            self.views = views
                .iter()
                .map(|(name, prefix)| {
                    torchsnap_gadget_ui::ViewInfo::new(*name, prefix.map(str::to_owned), false)
                })
                .collect();
            self
        }

        /// How many times `search` ran.
        pub(super) fn searches(&self) -> usize {
            self.searches.load(Ordering::SeqCst)
        }

        fn with_enabled(mut self, enabled: bool) -> Self {
            self.enabled = enabled;
            self
        }

        pub(super) fn with_search_response(mut self, response: GadgetResponse) -> Self {
            self.search_response = Some(response);
            self
        }

        /// The gadget may offer an inline view, as one with the
        /// `inline-view` permission.
        pub(super) fn with_inline_permission(mut self) -> Self {
            self.may_offer_inline = true;
            self
        }

        pub(super) fn with_execute_response(mut self, response: NativeOutcome) -> Self {
            self.execute_response = response;
            self
        }
    }

    impl Gadget for MockGadget {
        fn id(&self) -> &str {
            &self.id
        }

        fn may_offer_inline(&self) -> bool {
            self.may_offer_inline
        }

        fn search_prefixes(&self) -> Arc<[String]> {
            Arc::from(self.prefixes.as_slice())
        }

        fn views(&self) -> Arc<[torchsnap_gadget_ui::ViewInfo]> {
            Arc::from(self.views.as_slice())
        }

        fn settings_page(&self) -> Option<crate::settings::page::SettingsPage> {
            self.settings_page.clone()
        }
    }

    impl ErasedSearch for MockGadget {
        fn entries(&self) -> Vec<CatalogEntry> {
            self.catalog_entries.clone()
        }

        fn search(&self, _query: &str, _matched_prefix: Option<&str>) -> Option<GadgetResponse> {
            self.searches.fetch_add(1, Ordering::SeqCst);
            self.search_response.clone()
        }

        fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
            Ok(self.execute_response.clone())
        }
    }

    /// Helper to build a `ScoredEntry` with minimal boilerplate.
    pub(super) fn scored_entry(id: &str, score: u32) -> ScoredEntry {
        ScoredEntry {
            id: id.to_string(),
            title: id.to_string(),
            subtitle: None,
            icon: None,
            score,
            title_positions: Utf16Positions::empty(),
            subtitle_positions: Utf16Positions::empty(),
            actions: EntryActions::new(),
        }
    }

    // ---- the catalog of a WASM gadget -----------------------

    /// hello-world's catalog entry, as a native gadget returns it.
    fn greeting_entry() -> CatalogEntry {
        CatalogEntry {
            id: "greet".to_owned(),
            title: "Say Hello".to_owned(),
            subtitle: Some("Hello World WASM gadget".to_owned()),
            icon: Some(crate::commands::types::EntryIcon::HeroIcon(
                "hand-raised".to_owned(),
            )),
            keywords: vec!["hello".into(), "greet".into(), "test".into()],
            actions: EntryActions::new().primary("Run", "\"Greet\"".to_owned()),
        }
    }

    /// The committed catalog-gadget fixture, enabled: it publishes the same
    /// entry at enable.
    fn catalog_fixture(dir: &std::path::Path) -> crate::wasm::bridge::WasmGadgetBridge {
        use crate::wasm::source::GadgetSource;
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/catalog-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
            crate::wasm::source::DirectorySource::open(&fixture).expect("open the fixture"),
        );
        let bridge = crate::wasm::bridge::WasmGadgetBridge::new(
            source.manifest().clone(),
            crate::wasm::runtime::WasmRuntime::new().expect("runtime"),
            crate::wasm::logging::channel::LogContext::test_context(),
            source,
            dir,
            no_caps(),
        )
        .expect("bridge");
        Gadget::enable(&bridge).expect("the fixture enables");
        bridge
    }

    #[test]
    fn a_published_wasm_catalog_matches_like_the_same_native_catalog() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mut native = MockGadget::new("catalog-gadget");
        native.catalog_entries = vec![greeting_entry()];
        let native: Arc<dyn Gadget> = Arc::new(native);
        let wasm = catalog_fixture(tmp.path());
        let wasm: Arc<dyn Gadget> = Arc::new(wasm);
        let (frecency, _dir) = FrecencyStore::for_tests();
        frecency.record("catalog-gadget", "greet");

        let search = |gadget: &Arc<dyn Gadget>, query: &str| {
            let hits =
                GadgetHost::search_catalogs_static(std::slice::from_ref(gadget), &frecency, query);
            serde_json::to_value(&hits).expect("serializes")
        };
        for query in ["hello", "say", "greet", "test", "sh", "nothing-like-it"] {
            assert_eq!(search(&wasm, query), search(&native, query), "{query}");
        }

        // The values the native path gives, pinned: a title match is
        // highlighted, a keyword match is not, and the use above lifts the
        // score.
        let hits = GadgetHost::search_catalogs_static(&[Arc::clone(&wasm)], &frecency, "hello");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].source, "catalog-gadget");
        assert_eq!(hits[0].inner.title_positions.0, vec![4, 5, 6, 7, 8]);
        let unlifted = {
            let (fresh, _fresh_dir) = FrecencyStore::for_tests();
            GadgetHost::search_catalogs_static(&[Arc::clone(&wasm)], &fresh, "hello")[0]
                .inner
                .score
        };
        assert!(hits[0].inner.score > unlifted, "the use lifts the score");
        let keyword = GadgetHost::search_catalogs_static(&[Arc::clone(&wasm)], &frecency, "test");
        assert_eq!(keyword.len(), 1);
        assert!(keyword[0].inner.title_positions.0.is_empty());
        wasm.disable();
    }

    // ---- resolve_command -------------------------------------

    fn store_with_entry(actions: EntryActions) -> EntryStore {
        let store = EntryStore::new();
        let generation = store.begin_search();
        let mut entry = scored_entry("e1", 1);
        entry.actions = actions;
        store.insert(generation, "gadget-a", &[entry]);
        store
    }

    #[test]
    fn resolve_command_returns_the_command_in_the_slot() {
        let store = store_with_entry(EntryActions {
            copy: Some(Action::unlabeled("copy".to_string())),
            ..EntryActions::new().primary("Join", "join".to_string())
        });
        assert_eq!(
            resolve_command(&store, "gadget-a", "e1", Slot::Copy),
            Ok("copy".to_string())
        );
        assert_eq!(
            resolve_command(&store, "gadget-a", "e1", Slot::Primary),
            Ok("join".to_string())
        );
    }

    // ---- resolve_and_record_use -------------------------------

    fn store_with_settings_entry() -> EntryStore {
        store_with_entry(EntryActions {
            open_settings: Some(Action::unlabeled("settings".to_string())),
            ..EntryActions::new().primary("Join", "join".to_string())
        })
    }

    #[test]
    fn running_an_action_records_a_use() {
        let (frecency, _dir) = FrecencyStore::for_tests();
        let store = store_with_settings_entry();

        let command = resolve_and_record_use(&store, &frecency, "gadget-a", "e1", Slot::Primary);

        assert_eq!(command, Ok("join".to_string()));
        assert!(frecency.score("gadget-a", "e1") > 0);
    }

    // The prefix `view:` belongs to the items of views, which the host
    // records as `view:<view>:<key>`, so a result row whose key starts with
    // it is not recorded: it would count for an item of a view of that name.
    #[test]
    fn a_result_row_in_the_prefix_of_the_views_is_not_recorded() {
        let (frecency, _dir) = FrecencyStore::for_tests();
        let store = EntryStore::new();
        let generation = store.begin_search();
        let mut entry = scored_entry("view:picker:a", 1);
        entry.actions = EntryActions::new().primary("Join", "join".to_string());
        store.insert(generation, "gadget-a", &[entry]);

        let command = resolve_and_record_use(
            &store,
            &frecency,
            "gadget-a",
            "view:picker:a",
            Slot::Primary,
        );

        assert_eq!(command, Ok("join".to_string()), "the action still runs");
        assert_eq!(frecency.score("gadget-a", "view:picker:a"), 0);
        assert!(!records_use("view:picker:a"));
        assert!(records_use("picker:a"));
        assert!(records_use("View:a"), "the prefix is matched byte for byte");
    }

    // Frecency ranks what the user runs. An id the current search did
    // not return, or a slot the entry leaves empty, ran nothing.
    #[test]
    fn an_unresolved_action_records_nothing() {
        let (frecency, _dir) = FrecencyStore::for_tests();
        let store = store_with_settings_entry();

        let unknown = resolve_and_record_use(&store, &frecency, "gadget-a", "ghost", Slot::Primary);
        let empty = resolve_and_record_use(&store, &frecency, "gadget-a", "e1", Slot::Delete);

        assert_eq!(unknown, Err(Unresolved::UnknownEntry));
        assert_eq!(empty, Err(Unresolved::EmptySlot));
        assert_eq!(frecency.score("gadget-a", "ghost"), 0);
        assert_eq!(frecency.score("gadget-a", "e1"), 0);
    }

    // Opening an entry's settings inspects it rather than using it.
    #[test]
    fn opening_settings_records_nothing() {
        let (frecency, _dir) = FrecencyStore::for_tests();
        let store = store_with_settings_entry();

        let command =
            resolve_and_record_use(&store, &frecency, "gadget-a", "e1", Slot::OpenSettings);

        assert_eq!(command, Ok("settings".to_string()));
        assert_eq!(frecency.score("gadget-a", "e1"), 0);
    }

    #[test]
    fn resolve_command_reports_an_empty_slot() {
        let store = store_with_entry(EntryActions::new().primary("Join", "join".to_string()));
        assert_eq!(
            resolve_command(&store, "gadget-a", "e1", Slot::Delete),
            Err(Unresolved::EmptySlot)
        );
    }

    #[test]
    fn resolve_command_reports_an_unknown_entry() {
        let store = store_with_entry(EntryActions::new().primary("Join", "join".to_string()));
        assert_eq!(
            resolve_command(&store, "gadget-a", "missing", Slot::Primary),
            Err(Unresolved::UnknownEntry)
        );
        assert_eq!(
            resolve_command(&store, "gadget-b", "e1", Slot::Primary),
            Err(Unresolved::UnknownEntry)
        );
    }

    /// A slot with its own enable failures and a shortcut signal
    /// nobody reads, for tests that do not look at either.
    fn test_slot(gadget: Arc<dyn Gadget>, source_kind: GadgetSourceKind) -> GadgetSlot {
        let (shortcut_signal, _unread) = mpsc::channel(1);
        GadgetSlot::new(
            gadget,
            source_kind,
            SlotLinks {
                failures: Arc::new(EnableFailures::default()),
                crashes: Arc::new(CrashNotes::default()),
                problems: Arc::new(ProblemNotes::default()),
                status: Arc::new(StatusAnnouncer::default()),
                store: Arc::new(MemorySettings::with_keys(&[])),
                shortcut_signal,
                bundled_dev_ids: BundledDevIds::default(),
                refresh: RefreshHub::new(),
            },
            Collector::new(false).log(),
        )
    }

    /// Helper to wrap mock gadgets in `GadgetSlot`. Tests
    /// default slots to `GadgetSourceKind::Builtin` since
    /// they exercise host routing logic, not source-kind
    /// plumbing — dedicated tests below cover the source-kind
    /// path.
    fn gadget_slots(gadgets: Vec<MockGadget>) -> Vec<GadgetSlot> {
        gadgets
            .into_iter()
            .map(|p| {
                let enabled = p.enabled;
                let slot = test_slot(Arc::new(p), GadgetSourceKind::Builtin);
                slot.enabled.store(enabled, Ordering::Relaxed);
                slot
            })
            .collect()
    }

    // =======================================================
    // Gadget::search() contract tests
    // =======================================================

    #[test]
    fn default_search_returns_none() {
        let gadget = MockGadget::new("empty");
        assert!(ErasedSearch::search(&gadget, "anything", None).is_none());
    }

    #[test]
    fn search_returns_configured_response() {
        let gadget = MockGadget::new("test")
            .with_search_response(GadgetResponse::Results(vec![scored_entry("r1", 100)]));

        let result = ErasedSearch::search(&gadget, "query", None);
        assert!(result.is_some());

        match result.unwrap() {
            GadgetResponse::Results(entries) => {
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].id, "r1");
            }
            _ => panic!("expected Results variant"),
        }
    }

    // =======================================================
    // Gadget::search_prefixes() contract tests
    // =======================================================

    #[test]
    fn default_prefixes_are_empty() {
        let gadget = MockGadget::new("no-prefix");
        assert!(Gadget::search_prefixes(&gadget).is_empty());
    }

    #[test]
    fn configured_prefixes_returned() {
        let gadget = MockGadget::new("calc").with_prefixes(&["=", "calc "]);
        let prefixes = Gadget::search_prefixes(&gadget);
        assert_eq!(prefixes.len(), 2);
        assert_eq!(prefixes[0], "=");
        assert_eq!(prefixes[1], "calc ");
    }

    // =======================================================
    // find_prefix_match() tests
    // =======================================================

    #[test]
    fn no_gadgets_no_match() {
        let gadgets = gadget_slots(vec![]);
        assert!(find_prefix_match(&gadgets, "=2+2").is_none());
    }

    #[test]
    fn no_prefix_gadgets_no_match() {
        let gadgets = gadget_slots(vec![MockGadget::new("a"), MockGadget::new("b")]);
        assert!(find_prefix_match(&gadgets, "hello").is_none());
    }

    #[test]
    fn single_prefix_match() {
        let gadgets = gadget_slots(vec![MockGadget::new("calc").with_prefixes(&["="])]);
        let (gadget, prefix) = find_prefix_match(&gadgets, "=2+2").unwrap();
        assert_eq!(gadget.id(), "calc");
        assert_eq!(prefix, "=");
    }

    #[test]
    fn longest_prefix_wins() {
        let gadgets = gadget_slots(vec![
            MockGadget::new("short").with_prefixes(&["!"]),
            MockGadget::new("long").with_prefixes(&["!g"]),
        ]);

        // "!google" matches both "!" and "!g" — longest wins.
        let (gadget, prefix) = find_prefix_match(&gadgets, "!google").unwrap();
        assert_eq!(gadget.id(), "long");
        assert_eq!(prefix, "!g");
    }

    #[test]
    fn prefix_must_be_at_start() {
        let gadgets = gadget_slots(vec![MockGadget::new("calc").with_prefixes(&["="])]);
        // "hello =" doesn't start with "=".
        assert!(find_prefix_match(&gadgets, "hello =").is_none());
    }

    #[test]
    fn disabled_gadget_prefix_skipped() {
        let gadgets = gadget_slots(vec![
            MockGadget::new("calc")
                .with_prefixes(&["="])
                .with_enabled(false),
        ]);
        assert!(find_prefix_match(&gadgets, "=2+2").is_none());
    }

    #[test]
    fn disabled_gadget_skipped_fallback_to_shorter() {
        let gadgets = gadget_slots(vec![
            MockGadget::new("disabled-long")
                .with_prefixes(&["!g"])
                .with_enabled(false),
            MockGadget::new("enabled-short").with_prefixes(&["!"]),
        ]);

        let (gadget, prefix) = find_prefix_match(&gadgets, "!google").unwrap();
        assert_eq!(gadget.id(), "enabled-short");
        assert_eq!(prefix, "!");
    }

    // =======================================================
    // Who owns a prefix two gadgets claim
    // =======================================================

    fn kind_slot(id: &str, prefixes: &[&str], kind: GadgetSourceKind) -> GadgetSlot {
        test_slot(Arc::new(MockGadget::new(id).with_prefixes(prefixes)), kind)
    }

    #[test]
    fn a_bundled_gadget_keeps_a_prefix_a_user_gadget_claims_too() {
        let slots = vec![
            kind_slot("user", &["!"], GadgetSourceKind::User),
            kind_slot("bundled", &["!"], GadgetSourceKind::System),
        ];

        let (gadget, prefix) = find_prefix_match(&slots, "!x").expect("someone owns it");

        assert_eq!(gadget.id(), "bundled");
        assert_eq!(prefix, "!");
    }

    #[test]
    fn of_two_user_gadgets_the_one_that_started_first_keeps_the_prefix() {
        let slots = vec![
            kind_slot("later", &["!"], GadgetSourceKind::User),
            kind_slot("earlier", &["!"], GadgetSourceKind::User),
        ];
        slots[1].start_order.store(1, Ordering::SeqCst);
        slots[0].start_order.store(2, Ordering::SeqCst);

        let (gadget, _) = find_prefix_match(&slots, "!x").expect("someone owns it");

        assert_eq!(gadget.id(), "earlier");
    }

    #[test]
    fn the_loser_of_a_prefix_keeps_its_other_prefixes() {
        let slots = vec![
            kind_slot("user", &["!", "u:"], GadgetSourceKind::User),
            kind_slot("bundled", &["!"], GadgetSourceKind::Builtin),
        ];

        let (gadget, prefix) = find_prefix_match(&slots, "u:x").expect("the user's own prefix");

        assert_eq!(gadget.id(), "user");
        assert_eq!(prefix, "u:");
        assert_eq!(
            find_prefix_match(&slots, "!x").expect("owned").0.id(),
            "bundled"
        );
    }

    fn claims(slots: &[GadgetSlot], id: &str) -> Vec<(String, Option<String>)> {
        prefix_claims(slots, id)
            .into_iter()
            .map(|claim| (claim.prefix, claim.lost_to))
            .collect()
    }

    // =======================================================
    // Routing over search and view prefixes
    // =======================================================

    fn view_slot(
        id: &str,
        prefixes: &[&str],
        views: &[(&str, Option<&str>)],
        kind: GadgetSourceKind,
    ) -> GadgetSlot {
        test_slot(
            Arc::new(
                MockGadget::new(id)
                    .with_prefixes(prefixes)
                    .with_views(views),
            ),
            kind,
        )
    }

    #[test]
    fn a_view_prefix_claim_carries_what_people_call_the_view() {
        let gadget = MockGadget::new("calc").with_views(&[("calc", Some("="))]);
        let mut gadget = gadget;
        gadget.views[0] = gadget.views[0]
            .clone()
            .with_title(Some("Calculator".into()));
        let slots = vec![test_slot(Arc::new(gadget), GadgetSourceKind::System)];

        let claims = prefix_claims(&slots, "calc");

        assert_eq!(claims[0].view.as_deref(), Some("calc"));
        assert_eq!(claims[0].view_title.as_deref(), Some("Calculator"));
    }

    fn view_route(gadget: &str, view: &str, prefix: &str) -> Route {
        Route::View {
            gadget: gadget.to_owned(),
            view: view.to_owned(),
            prefix: prefix.to_owned(),
        }
    }

    fn search_route(gadget: &str, prefix: &str) -> Route {
        Route::Search {
            gadget: gadget.to_owned(),
            prefix: prefix.to_owned(),
        }
    }

    #[test]
    fn route_picks_the_longest_prefix_across_search_and_view_prefixes() {
        let slots = vec![
            view_slot(
                "notes",
                &["n:"],
                &[("list", Some("n:l ")), ("plain", None)],
                GadgetSourceKind::User,
            ),
            kind_slot("calc", &["="], GadgetSourceKind::System),
        ];

        assert_eq!(
            route_of(&slots, "n:l milk"),
            view_route("notes", "list", "n:l ")
        );
        assert_eq!(route_of(&slots, "n:l"), search_route("notes", "n:"));
        assert_eq!(route_of(&slots, "n:x"), search_route("notes", "n:"));
        assert_eq!(route_of(&slots, "=2+2"), search_route("calc", "="));
        assert_eq!(route_of(&slots, "milk"), Route::Plain);
        assert_eq!(route_of(&slots, ""), Route::Plain);
    }

    #[test]
    fn a_disabled_gadget_routes_no_view() {
        let slots = vec![view_slot(
            "notes",
            &[],
            &[("list", Some("v "))],
            GadgetSourceKind::User,
        )];
        slots[0].enabled.store(false, Ordering::SeqCst);

        assert_eq!(route_of(&slots, "v milk"), Route::Plain);
    }

    #[test]
    fn two_gadgets_with_one_view_prefix_route_to_the_bundled_one() {
        let slots = vec![
            view_slot("user", &[], &[("mine", Some("="))], GadgetSourceKind::User),
            view_slot(
                "calc",
                &[],
                &[("calc", Some("="))],
                GadgetSourceKind::System,
            ),
        ];

        assert_eq!(route_of(&slots, "=2"), view_route("calc", "calc", "="));
        let user = prefix_claims(&slots, "user");
        assert_eq!(
            user,
            [PrefixClaim {
                prefix: "=".into(),
                lost_to: Some("calc".into()),
                view: Some("mine".into()),
                view_title: None,
            }]
        );
        assert_eq!(prefix_claims(&slots, "calc")[0].lost_to, None);
    }

    #[test]
    fn two_gadgets_with_one_view_prefix_route_to_the_one_enabled_first() {
        let slots = vec![
            view_slot("later", &[], &[("a", Some("!"))], GadgetSourceKind::User),
            view_slot("earlier", &[], &[("b", Some("!"))], GadgetSourceKind::User),
        ];
        slots[1].start_order.store(1, Ordering::SeqCst);
        slots[0].start_order.store(2, Ordering::SeqCst);

        assert_eq!(route_of(&slots, "!x"), view_route("earlier", "b", "!"));
        assert_eq!(
            claims(&slots, "later"),
            [("!".into(), Some("earlier".into()))]
        );
    }

    #[test]
    fn a_view_prefix_competes_with_another_gadgets_search_prefix() {
        let slots = vec![
            view_slot("user", &[], &[("mine", Some(":"))], GadgetSourceKind::User),
            kind_slot("emoji", &[":"], GadgetSourceKind::System),
        ];

        assert_eq!(route_of(&slots, ":smile"), search_route("emoji", ":"));
        assert_eq!(claims(&slots, "user"), [(":".into(), Some("emoji".into()))]);
    }

    #[test]
    fn a_gadget_lists_its_search_prefixes_before_its_view_prefixes() {
        let slots = vec![view_slot(
            "notes",
            &["n:"],
            &[("list", Some("v ")), ("plain", None)],
            GadgetSourceKind::User,
        )];

        let listed: Vec<(String, Option<String>)> = prefix_claims(&slots, "notes")
            .into_iter()
            .map(|claim| (claim.prefix, claim.view))
            .collect();
        assert_eq!(
            listed,
            [("n:".into(), None), ("v ".into(), Some("list".into()))]
        );
    }

    #[test]
    fn a_gadget_lists_the_prefixes_it_claims_and_owns() {
        let slots = vec![kind_slot(
            "calc",
            &["=", "calc:"],
            GadgetSourceKind::Builtin,
        )];

        assert_eq!(
            claims(&slots, "calc"),
            [("=".to_string(), None), ("calc:".to_string(), None)]
        );
    }

    #[test]
    fn the_loser_of_a_prefix_lists_it_with_the_gadget_that_owns_it() {
        let slots = vec![
            kind_slot("user", &["!", "u:"], GadgetSourceKind::User),
            kind_slot("bundled", &["!"], GadgetSourceKind::Builtin),
        ];

        assert_eq!(
            claims(&slots, "user"),
            [
                ("!".to_string(), Some("bundled".to_string())),
                ("u:".to_string(), None)
            ]
        );
        assert_eq!(claims(&slots, "bundled"), [("!".to_string(), None)]);
    }

    #[test]
    fn a_gadget_that_is_off_or_unknown_lists_no_prefixes() {
        let slots = vec![kind_slot("calc", &["="], GadgetSourceKind::Builtin)];
        slots[0].enabled.store(false, Ordering::SeqCst);

        assert!(claims(&slots, "calc").is_empty());
        assert!(claims(&slots, "nobody").is_empty());
    }

    #[test]
    fn a_gadget_that_started_gets_an_order_and_one_that_stopped_loses_it() {
        let first = test_slot(Arc::new(MockGadget::new("first")), GadgetSourceKind::User);
        let second = test_slot(Arc::new(MockGadget::new("second")), GadgetSourceKind::User);

        first.running.store(true, Ordering::SeqCst);
        first.note_start();
        second.running.store(true, Ordering::SeqCst);
        second.note_start();
        let (one, two) = (
            first.start_order.load(Ordering::SeqCst),
            second.start_order.load(Ordering::SeqCst),
        );
        assert!(one > 0 && two > one, "{one} then {two}");

        first.note_start();
        assert_eq!(
            first.start_order.load(Ordering::SeqCst),
            one,
            "kept while it runs"
        );
        first.running.store(false, Ordering::SeqCst);
        first.note_start();
        assert_eq!(first.start_order.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_gadget_that_starts_or_stops_announces_the_change_and_a_setting_change_does_not() {
        let slot = test_slot(Arc::new(MockGadget::new("g")), GadgetSourceKind::User);
        let announced = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&announced);
        slot.status.set_on_change(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });

        slot.start();
        assert_eq!(announced.load(Ordering::SeqCst), 1, "it runs now");

        slot.submit(SlotChange::Setting("theme".into()), serde_json::Value::Null);
        assert_eq!(announced.load(Ordering::SeqCst), 1, "it ran before");

        slot.submit(SlotChange::Enabled, serde_json::Value::Bool(false));
        assert_eq!(announced.load(Ordering::SeqCst), 2, "it stopped");
    }

    #[test]
    fn starting_a_slot_notes_its_place_and_switching_it_off_clears_it() {
        let slot = test_slot(Arc::new(MockGadget::new("g")), GadgetSourceKind::User);

        slot.start();
        assert!(slot.running.load(Ordering::SeqCst));
        assert!(slot.start_order.load(Ordering::SeqCst) > 0);

        slot.submit(SlotChange::Enabled, serde_json::Value::Bool(false));
        assert_eq!(slot.start_order.load(Ordering::SeqCst), 0);
    }

    // =======================================================
    // Dispatch target (execute, settings page items)
    // =======================================================

    #[test]
    fn dispatch_target_is_the_enabled_gadget_with_that_id() {
        let slots = gadget_slots(vec![MockGadget::new("calc"), MockGadget::new("emoji")]);
        let slot = find_dispatch_target(&slots, "emoji").expect("emoji is enabled");
        assert_eq!(slot.gadget.id(), "emoji");
    }

    #[test]
    fn dispatch_target_rejects_an_unknown_gadget() {
        let slots = gadget_slots(vec![MockGadget::new("calc")]);
        let err = find_dispatch_target(&slots, "emoji")
            .err()
            .expect("no such gadget");
        assert!(err.to_string().contains("unknown gadget source: emoji"));
    }

    // A gadget can be disabled between the search that listed its entry
    // and the user pressing Enter, or while its custom view is mounted.
    // Disabling tears down a WASM gadget's runtime state, so the host
    // refuses the call instead of reaching into it.
    #[test]
    fn dispatch_target_rejects_a_disabled_gadget() {
        let slots = gadget_slots(vec![MockGadget::new("calc").with_enabled(false)]);
        let err = find_dispatch_target(&slots, "calc")
            .err()
            .expect("calc is disabled");
        assert!(err.to_string().contains("gadget `calc` is disabled"));
    }

    #[test]
    fn multi_char_prefix() {
        let gadgets = gadget_slots(vec![
            MockGadget::new("emoji").with_prefixes(&[":"]),
            MockGadget::new("http").with_prefixes(&["http://", "https://"]),
        ]);

        let (gadget, prefix) = find_prefix_match(&gadgets, "https://example.com").unwrap();
        assert_eq!(gadget.id(), "http");
        assert_eq!(prefix, "https://");
    }

    #[test]
    fn exact_prefix_query() {
        // Query is exactly the prefix with nothing after it.
        let gadgets = gadget_slots(vec![MockGadget::new("emoji").with_prefixes(&[":"])]);
        let (gadget, prefix) = find_prefix_match(&gadgets, ":").unwrap();
        assert_eq!(gadget.id(), "emoji");
        assert_eq!(prefix, ":");
    }

    #[test]
    fn multiple_prefixes_same_gadget() {
        let gadgets = gadget_slots(vec![
            MockGadget::new("multi").with_prefixes(&["http://", "https://"]),
        ]);

        let (_, prefix) = find_prefix_match(&gadgets, "http://foo.com").unwrap();
        assert_eq!(prefix, "http://");

        let (_, prefix) = find_prefix_match(&gadgets, "https://foo.com").unwrap();
        assert_eq!(prefix, "https://");
    }

    // =======================================================
    // process_gadget_response() tests
    // =======================================================

    #[test]
    fn results_response_extracts_entries() {
        let response = GadgetResponse::Results(vec![scored_entry("a", 100), scored_entry("b", 50)]);
        let entries = process_gadget_response(response, "test-gadget");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].inner.id, "a");
        assert_eq!(entries[1].inner.id, "b");
        assert_eq!(entries[0].source, "test-gadget");
    }

    #[test]
    fn empty_results_yields_empty_entries() {
        let response = GadgetResponse::Results(vec![]);
        let entries = process_gadget_response(response, "p");
        assert!(entries.is_empty());
    }

    #[test]
    fn source_id_propagated_to_entries() {
        let response = GadgetResponse::Results(vec![scored_entry("x", 1)]);
        let entries = process_gadget_response(response, "my-gadget");
        assert_eq!(entries[0].source, "my-gadget");
    }

    // =======================================================
    // GadgetSourceKind plumbing through the slot
    // =======================================================

    /// Every variant must survive `GadgetSlot::new`. The
    /// field drives the source badge of the Gadgets page, so a slot
    /// that silently dropped the kind would present the
    /// wrong origin to the user.
    #[test]
    fn slot_preserves_every_source_kind_variant() {
        for kind in [
            GadgetSourceKind::Builtin,
            GadgetSourceKind::System,
            GadgetSourceKind::User,
            GadgetSourceKind::Dev,
        ] {
            let slot = test_slot(Arc::new(MockGadget::new("probe")), kind);
            assert_eq!(slot.source_kind, kind);
        }
    }

    /// Aggregation across multiple slots yields the gadget-id →
    /// source-kind map exposed to the Gadgets page. This mirrors
    /// the body of `GadgetHost::gadget_sources`; together with
    /// the per-slot preservation test above it is sufficient
    /// coverage for the command's output without constructing
    /// a full `GadgetHost` (which would require a real
    /// `Store` + `FrecencyStore`).
    // =======================================================
    // MockGadget::execute() contract tests
    // =======================================================

    #[test]
    fn mock_execute_returns_default_nothing() {
        let gadget = MockGadget::new("test");
        // Cannot call execute() directly without an AppHandle,
        // but we can verify the configured response is used via
        // the trait method through a slot. For now, verify the
        // field default.
        assert_eq!(gadget.execute_response, NativeOutcome::none());
    }

    #[test]
    fn mock_execute_returns_configured_response() {
        let gadget = MockGadget::new("test").with_execute_response(NativeOutcome::dismiss());
        assert_eq!(gadget.execute_response, NativeOutcome::dismiss());
    }

    // =======================================================
    // GadgetSourceKind plumbing through the slot
    // =======================================================

    #[test]
    fn settings_pages_list_only_the_gadgets_that_declare_one() {
        let page = crate::settings::page::SettingsPage {
            sections: Vec::new(),
        };
        let slots = [
            test_slot(
                Arc::new(MockGadget::new("with-page").with_settings_page(page.clone())),
                GadgetSourceKind::System,
            ),
            test_slot(
                Arc::new(MockGadget::new("without-page")),
                GadgetSourceKind::Builtin,
            ),
        ];
        let pages = settings_pages_of(&slots);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages.get("with-page"), Some(&page));
    }

    #[test]
    fn slot_aggregation_produces_expected_source_map() {
        let slots = [
            test_slot(
                Arc::new(MockGadget::new("builtin-a")),
                GadgetSourceKind::Builtin,
            ),
            test_slot(
                Arc::new(MockGadget::new("system-x")),
                GadgetSourceKind::System,
            ),
            test_slot(Arc::new(MockGadget::new("user-y")), GadgetSourceKind::User),
            test_slot(Arc::new(MockGadget::new("dev-z")), GadgetSourceKind::Dev),
        ];
        let map: std::collections::HashMap<String, GadgetSourceKind> = slots
            .iter()
            .map(|slot| (slot.gadget.id().to_string(), slot.source_kind))
            .collect();

        assert_eq!(map.len(), 4);
        assert_eq!(map["builtin-a"], GadgetSourceKind::Builtin);
        assert_eq!(map["system-x"], GadgetSourceKind::System);
        assert_eq!(map["user-y"], GadgetSourceKind::User);
        assert_eq!(map["dev-z"], GadgetSourceKind::Dev);
    }

    // -------------------------------------------------------
    // Gadget construction
    //
    // `WasmGadgetBridge::new` compiles the gadget's WASM and fails
    // on a corrupt or incompatible binary. That failure must reach
    // the loader as an error, which logs it and moves on to the
    // next gadget.
    // -------------------------------------------------------

    fn no_caps() -> Arc<crate::caps::ProvisionedCaps> {
        Arc::new(crate::caps::ProvisionedCaps {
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
            path_resolver: None,
        })
    }

    #[test]
    fn a_failing_gadget_factory_yields_an_error_and_no_slot() {
        let (shortcut_signal, _unread) = mpsc::channel(1);
        let result = build_slot::<MockGadget, _>(
            no_caps(),
            |_caps| anyhow::bail!("compile WASM component"),
            GadgetSourceKind::User,
            SlotLinks {
                failures: Arc::new(EnableFailures::default()),
                crashes: Arc::new(CrashNotes::default()),
                problems: Arc::new(ProblemNotes::default()),
                status: Arc::new(StatusAnnouncer::default()),
                store: Arc::new(MemorySettings::with_keys(&[])),
                shortcut_signal,
                bundled_dev_ids: BundledDevIds::default(),
                refresh: RefreshHub::new(),
            },
            Collector::new(false).log(),
        );

        let error = result.err().expect("a failing factory yields no slot");
        assert_eq!(
            format!("{error:#}"),
            "construct the gadget: compile WASM component"
        );
    }

    #[test]
    fn a_constructed_gadget_becomes_a_slot_reporting_to_the_host() {
        let failures = Arc::new(EnableFailures::default());
        let (shortcut_signal, mut shortcut_signals) = mpsc::channel(1);

        let slot = build_slot(
            no_caps(),
            |_caps| Ok(MockGadget::new("weather")),
            GadgetSourceKind::Dev,
            SlotLinks {
                failures: Arc::clone(&failures),
                crashes: Arc::new(CrashNotes::default()),
                problems: Arc::new(ProblemNotes::default()),
                status: Arc::new(StatusAnnouncer::default()),
                store: Arc::new(MemorySettings::with_keys(&[])),
                shortcut_signal,
                bundled_dev_ids: BundledDevIds::default(),
                refresh: RefreshHub::new(),
            },
            Collector::new(false).log(),
        )
        .expect("a succeeding factory yields a slot");

        assert_eq!(slot.gadget.id(), "weather");
        assert_eq!(slot.source_kind, GadgetSourceKind::Dev);
        assert!(Arc::ptr_eq(&slot.failures, &failures));
        slot.shortcut_signal
            .try_send(())
            .expect("the slot holds the host's sender");
        assert!(shortcut_signals.try_recv().is_ok());
    }

    // -------------------------------------------------------
    // Recorder accelerators
    //
    // The shortcut recorder writes these accelerator strings to
    // the settings store and `register_all_shortcuts` parses
    // them into `Shortcut`s. Shortcut planning finds collisions
    // by comparing parsed shortcuts with `==`, so every combo the
    // recorder can produce must parse, and combos that differ
    // only in a modifier must stay distinct.
    // -------------------------------------------------------

    /// Non-modifier keys as `buildAccelerator` spells them: `e.code`
    /// with `Key` and `Digit` stripped.
    const RECORDER_KEYS: &[&str] = &[
        "A",
        "K",
        "Z",
        "0",
        "5",
        "9",
        "Space",
        "Enter",
        "Tab",
        "Backspace",
        "Delete",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "Minus",
        "Equal",
        "BracketLeft",
        "BracketRight",
        "Backslash",
        "Semicolon",
        "Quote",
        "Backquote",
        "Comma",
        "Period",
        "Slash",
        "F1",
        "F12",
        "F13",
        "F24",
    ];

    /// Modifier tokens in the order `buildAccelerator` writes them.
    fn recorder_modifiers() -> [(&'static str, global_hotkey::hotkey::Modifiers); 4] {
        use global_hotkey::hotkey::Modifiers;
        [
            ("Control", Modifiers::CONTROL),
            ("Alt", Modifiers::ALT),
            ("Shift", Modifiers::SHIFT),
            ("Super", Modifiers::SUPER),
        ]
    }

    #[test]
    fn every_modifier_combination_the_recorder_writes_parses_into_a_distinct_shortcut() {
        use global_hotkey::hotkey::Modifiers;

        let modifiers = recorder_modifiers();
        let mut parsed: Vec<(String, Shortcut)> = Vec::new();

        // Each bit of `mask` picks one modifier, so 0..16 covers every
        // subset from no modifier to all four.
        for mask in 0u8..16 {
            let chosen: Vec<_> = modifiers
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, modifier)| *modifier)
                .collect();
            let expected_mods = chosen
                .iter()
                .fold(Modifiers::empty(), |acc, (_, flag)| acc | *flag);

            for key in RECORDER_KEYS {
                let accelerator = chosen
                    .iter()
                    .map(|(token, _)| *token)
                    .chain(std::iter::once(*key))
                    .collect::<Vec<_>>()
                    .join("+");
                let shortcut = accelerator
                    .parse::<Shortcut>()
                    .unwrap_or_else(|e| panic!("{accelerator} should parse: {e}"));
                assert_eq!(shortcut.mods, expected_mods, "modifiers of {accelerator}");
                parsed.push((accelerator, shortcut));
            }
        }

        for (i, (a_name, a)) in parsed.iter().enumerate() {
            for (b_name, b) in parsed.iter().skip(i + 1) {
                assert_ne!(a, b, "{a_name} and {b_name} must be different shortcuts");
            }
        }
    }

    #[test]
    fn ctrl_and_cmd_stay_different_shortcuts() {
        let ctrl = "Control+K".parse::<Shortcut>().expect("Control+K parses");
        let cmd = "Super+K".parse::<Shortcut>().expect("Super+K parses");
        assert_ne!(ctrl, cmd);
    }

    // Shortcuts saved before the recorder wrote `Super` and `Control`
    // use `CommandOrControl`, which keeps meaning Cmd on macOS.
    #[cfg(target_os = "macos")]
    #[test]
    fn saved_command_or_control_shortcuts_still_mean_cmd_on_macos() {
        let saved = "CommandOrControl+Shift+Space"
            .parse::<Shortcut>()
            .expect("the saved accelerator parses");
        let recorded = "Shift+Super+Space"
            .parse::<Shortcut>()
            .expect("the recorded accelerator parses");
        assert_eq!(saved, recorded);
    }

    #[test]
    fn every_function_key_the_recorder_accepts_parses() {
        for n in 1..=24 {
            let accelerator = format!("F{n}");
            assert!(
                accelerator.parse::<Shortcut>().is_ok(),
                "{accelerator} should parse"
            );
        }
    }

    // =======================================================
    // Settings change routing and delivery through a slot
    //
    // These tests drive `route_setting_key` and `GadgetSlot::submit`, which make up
    // `handle_setting_changed` apart from the slot lookup.
    // =======================================================

    pub(in crate::gadget_host) mod setting_dispatch {
        use std::sync::Mutex;
        use std::sync::atomic::AtomicUsize;
        use std::sync::mpsc as std_mpsc;

        use serde_json::json;

        use super::*;

        // ---------------------------------------------------
        // Recording gadget with one-shot gates
        // ---------------------------------------------------

        /// How long a test waits at a gate before it fails instead of
        /// hanging the whole test binary.
        const GATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

        /// Held by the gadget: the first call through it reports that
        /// it started and waits until the test releases it. Later calls
        /// pass straight through, so a test never waits on a call it
        /// did not expect.
        struct Gate {
            started: std_mpsc::Sender<()>,
            release: std_mpsc::Receiver<()>,
        }

        /// Held by the test.
        struct GateControl {
            started: std_mpsc::Receiver<()>,
            release: std_mpsc::Sender<()>,
        }

        impl GateControl {
            fn wait_until_started(&self) {
                self.started
                    .recv_timeout(GATE_TIMEOUT)
                    .expect("the gated call did not start within 10 s");
            }

            fn release(&self) {
                self.release.send(()).expect("the gated call waits");
            }
        }

        fn gate() -> (Mutex<Option<Gate>>, GateControl) {
            let (started_tx, started_rx) = std_mpsc::channel();
            let (release_tx, release_rx) = std_mpsc::channel();
            (
                Mutex::new(Some(Gate {
                    started: started_tx,
                    release: release_rx,
                })),
                GateControl {
                    started: started_rx,
                    release: release_tx,
                },
            )
        }

        /// Spins until `condition` holds, failing after [`GATE_TIMEOUT`]
        /// instead of hanging the test binary.
        pub(in crate::gadget_host) fn wait_until(what: &str, condition: impl Fn() -> bool) {
            let deadline = std::time::Instant::now() + GATE_TIMEOUT;
            while !condition() {
                assert!(
                    std::time::Instant::now() < deadline,
                    "{what} did not happen within 10 s"
                );
                std::thread::yield_now();
            }
        }

        fn pass(gate: &Mutex<Option<Gate>>) {
            let gate = gate.lock().expect("not poisoned").take();
            if let Some(gate) = gate {
                gate.started.send(()).expect("the test waits for the start");
                gate.release
                    .recv_timeout(GATE_TIMEOUT)
                    .expect("the test did not release the gate within 10 s");
            }
        }

        struct RecordingGadget {
            id: &'static str,
            fail_enable: bool,
            enables: AtomicUsize,
            disables: AtomicUsize,
            setting_changes: Mutex<Vec<(String, serde_json::Value)>>,
            /// A `setting_changed` for this key panics after recording it.
            panic_on_setting: Option<&'static str>,
            /// `disable()` panics after recording the call.
            panic_on_disable: bool,
            /// `begin_shutdown()` panics after recording the call.
            panic_on_begin_shutdown: bool,
            /// Whether each `setting_changed` ran inside a recovery scope.
            in_scope: Mutex<Vec<bool>>,
            enable_gate: Mutex<Option<Gate>>,
            setting_gate: Mutex<Option<Gate>>,
            /// The hook the host installed, to call as a crashing gadget would.
            crash_hook: Mutex<Option<CrashHook>>,
            /// `enable()` and `disable()` start and end, in order.
            events: Mutex<Vec<&'static str>>,
            /// How many of `enable()` and `disable()` run at this moment.
            in_flight: AtomicUsize,
            /// The most `enable()` and `disable()` calls that ran at once.
            max_in_flight: AtomicUsize,
            has_disable: bool,
            /// What `begin_shutdown`, `disable_by` and `abort_start` saw, in
            /// order, each with its place in the order of all such calls.
            teardown: Mutex<Vec<(&'static str, usize)>>,
            /// The deadline `disable_by` got.
            deadline: Mutex<Option<std::time::Instant>>,
            /// A `disable_by` of a gadget that is stuck in host code waits
            /// for `abort_calls` and notes whether the cut came.
            stuck: bool,
            cut: (Mutex<bool>, std::sync::Condvar),
            /// When each `abort_calls` came.
            cut_at: Mutex<Vec<std::time::Instant>>,
            /// Whether the cut was there when the stuck `disable_by` ended.
            ended_cut: AtomicBool,
            /// Native views the host runs while the gadget runs.
            ui: Option<Arc<dyn crate::views::ErasedUi>>,
        }

        impl Default for RecordingGadget {
            fn default() -> Self {
                Self {
                    id: "recorder",
                    fail_enable: false,
                    enables: AtomicUsize::new(0),
                    disables: AtomicUsize::new(0),
                    setting_changes: Mutex::new(Vec::new()),
                    panic_on_setting: None,
                    panic_on_disable: false,
                    panic_on_begin_shutdown: false,
                    in_scope: Mutex::new(Vec::new()),
                    enable_gate: Mutex::new(None),
                    setting_gate: Mutex::new(None),
                    crash_hook: Mutex::new(None),
                    events: Mutex::new(Vec::new()),
                    in_flight: AtomicUsize::new(0),
                    max_in_flight: AtomicUsize::new(0),
                    has_disable: true,
                    teardown: Mutex::new(Vec::new()),
                    deadline: Mutex::new(None),
                    stuck: false,
                    cut: (Mutex::new(false), std::sync::Condvar::new()),
                    cut_at: Mutex::new(Vec::new()),
                    ended_cut: AtomicBool::new(false),
                    ui: None,
                }
            }
        }

        /// Numbers the teardown calls of all recorders, so a test can tell
        /// which gadget's call came first.
        static TEARDOWN_ORDER: AtomicUsize = AtomicUsize::new(0);

        impl RecordingGadget {
            fn note_teardown(&self, call: &'static str) {
                let place = TEARDOWN_ORDER.fetch_add(1, Ordering::SeqCst);
                self.teardown
                    .lock()
                    .expect("not poisoned")
                    .push((call, place));
            }

            fn teardown_calls(&self) -> Vec<(&'static str, usize)> {
                self.teardown.lock().expect("not poisoned").clone()
            }

            fn begin(&self, event: &'static str) {
                let running = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                self.max_in_flight.fetch_max(running, Ordering::SeqCst);
                self.events.lock().expect("not poisoned").push(event);
            }

            fn end(&self, event: &'static str) {
                self.events.lock().expect("not poisoned").push(event);
                self.in_flight.fetch_sub(1, Ordering::SeqCst);
            }

            /// A gadget whose `disable_by` returns only once `abort_calls`
            /// came, or after two seconds, so a missing cut fails a test
            /// instead of hanging it.
            fn stuck_until_cut(mut self) -> Self {
                self.stuck = true;
                self
            }

            fn cut_times(&self) -> Vec<std::time::Instant> {
                self.cut_at.lock().expect("not poisoned").clone()
            }

            fn without_disable(mut self) -> Self {
                self.has_disable = false;
                self
            }

            fn with_enable_gate(mut self) -> (Self, GateControl) {
                let (gate, control) = gate();
                self.enable_gate = gate;
                (self, control)
            }

            fn with_views(mut self, ui: Arc<dyn crate::views::ErasedUi>) -> Self {
                self.ui = Some(ui);
                self
            }

            fn with_setting_gate(mut self) -> (Self, GateControl) {
                let (gate, control) = gate();
                self.setting_gate = gate;
                (self, control)
            }
        }

        impl ErasedSearch for RecordingGadget {
            fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
                Ok(NativeOutcome::none())
            }
        }

        impl Gadget for RecordingGadget {
            fn id(&self) -> &str {
                self.id
            }

            fn enable(&self) -> anyhow::Result<()> {
                self.enables.fetch_add(1, Ordering::SeqCst);
                self.begin("enable-start");
                pass(&self.enable_gate);
                self.end("enable-end");
                if self.fail_enable {
                    anyhow::bail!("no display");
                }
                Ok(())
            }

            fn disable(&self) {
                self.disables.fetch_add(1, Ordering::SeqCst);
                self.begin("disable-start");
                self.end("disable-end");
                if self.panic_on_disable {
                    panic!("gadget bug in disable");
                }
            }

            fn has_disable(&self) -> bool {
                self.has_disable
            }

            fn ui(&self) -> Option<Arc<dyn crate::views::ErasedUi>> {
                self.ui.clone()
            }

            fn begin_shutdown(&self) {
                self.note_teardown("begin_shutdown");
                if self.panic_on_begin_shutdown {
                    panic!("gadget bug in begin_shutdown");
                }
            }

            fn disable_by(&self, deadline: std::time::Instant) {
                self.note_teardown("disable_by");
                *self.deadline.lock().expect("not poisoned") = Some(deadline);
                if self.stuck {
                    let (flag, cut) = &self.cut;
                    let (flag, _) = cut
                        .wait_timeout_while(
                            flag.lock().expect("not poisoned"),
                            std::time::Duration::from_secs(2),
                            |cut| !*cut,
                        )
                        .expect("not poisoned");
                    self.ended_cut.store(*flag, Ordering::SeqCst);
                }
                self.disable();
            }

            fn abort_calls(&self) {
                self.cut_at
                    .lock()
                    .expect("not poisoned")
                    .push(std::time::Instant::now());
                let (flag, cut) = &self.cut;
                *flag.lock().expect("not poisoned") = true;
                cut.notify_all();
            }

            fn abort_start(&self) {
                self.note_teardown("abort_start");
            }

            fn set_crash_hook(&self, hook: CrashHook) {
                *self.crash_hook.lock().expect("not poisoned") = Some(hook);
            }

            fn setting_changed(&self, key: &str, value: serde_json::Value) {
                self.setting_changes
                    .lock()
                    .expect("not poisoned")
                    .push((key.to_string(), value));
                self.in_scope
                    .lock()
                    .expect("not poisoned")
                    .push(crate::panics::is_recovering());
                pass(&self.setting_gate);
                if self.panic_on_setting == Some(key) {
                    panic!("gadget bug in setting_changed");
                }
            }
        }

        // ---------------------------------------------------
        // Fixture
        // ---------------------------------------------------

        struct Fixture {
            slot: Arc<GadgetSlot>,
            gadget: Arc<RecordingGadget>,
            failures: Arc<EnableFailures>,
            crashes: Arc<CrashNotes>,
            store: Arc<MemorySettings>,
            shortcut_signals: mpsc::Receiver<()>,
        }

        /// A slot for `gadget`, running when `active`.
        fn fixture(gadget: RecordingGadget, active: bool) -> Fixture {
            fixture_logging_to(gadget, active, Collector::new(false).log())
        }

        /// Like `fixture`, on a settings store of the test's making.
        fn fixture_on_store(
            gadget: RecordingGadget,
            active: bool,
            store: MemorySettings,
        ) -> Fixture {
            fixture_with(gadget, active, Collector::new(false).log(), store)
        }

        /// Like `fixture`, with the slot's records going to `console`.
        fn fixture_logging_to(gadget: RecordingGadget, active: bool, console: Log) -> Fixture {
            fixture_with(
                gadget,
                active,
                console,
                MemorySettings::with_keys(&["enabled.recorder"]),
            )
        }

        fn fixture_with(
            gadget: RecordingGadget,
            active: bool,
            console: Log,
            store: MemorySettings,
        ) -> Fixture {
            let gadget = Arc::new(gadget);
            let failures = Arc::new(EnableFailures::default());
            let crashes = Arc::new(CrashNotes::default());
            let store = Arc::new(store);
            let (shortcut_signal, shortcut_signals) = mpsc::channel(16);
            let slot = GadgetSlot::new(
                Arc::clone(&gadget) as Arc<dyn Gadget>,
                GadgetSourceKind::Builtin,
                SlotLinks {
                    failures: Arc::clone(&failures),
                    crashes: Arc::clone(&crashes),
                    problems: Arc::new(ProblemNotes::default()),
                    status: Arc::new(StatusAnnouncer::default()),
                    store: Arc::clone(&store) as Arc<dyn SettingsStore>,
                    shortcut_signal,
                    bundled_dev_ids: BundledDevIds::default(),
                    refresh: RefreshHub::new(),
                },
                console,
            );
            slot.enabled.store(active, Ordering::SeqCst);
            Fixture {
                slot: Arc::new(slot),
                gadget,
                failures,
                crashes,
                store,
                shortcut_signals,
            }
        }

        impl Fixture {
            /// A switch-off gives the native views' calls `wait`.
            fn with_native_views_wait(mut self, wait: std::time::Duration) -> Self {
                Arc::get_mut(&mut self.slot)
                    .expect("the slot is not shared yet")
                    .native_views_wait = wait;
                self
            }

            /// The gadget started earlier: its `enable()` returned.
            fn already_running(self) -> Self {
                self.slot.running.store(true, Ordering::SeqCst);
                self
            }

            fn enables(&self) -> usize {
                self.gadget.enables.load(Ordering::SeqCst)
            }

            fn disables(&self) -> usize {
                self.gadget.disables.load(Ordering::SeqCst)
            }

            fn events(&self) -> Vec<&'static str> {
                self.gadget.events.lock().expect("not poisoned").clone()
            }

            fn max_in_flight(&self) -> usize {
                self.gadget.max_in_flight.load(Ordering::SeqCst)
            }

            /// Start the gadget at launch on a thread of its own, as the
            /// blocking job of `start_gadgets` does.
            fn start_on_thread(&self) -> std::thread::JoinHandle<()> {
                let slot = Arc::clone(&self.slot);
                std::thread::spawn(move || slot.start())
            }

            fn setting_changes(&self) -> Vec<(String, serde_json::Value)> {
                self.gadget
                    .setting_changes
                    .lock()
                    .expect("not poisoned")
                    .clone()
            }

            /// Call the hook the host installed, as the gadget does when it
            /// crashed.
            fn crash(&self, cause: &str) {
                let hook = self
                    .gadget
                    .crash_hook
                    .lock()
                    .expect("not poisoned")
                    .clone()
                    .expect("the host installed a crash hook");
                hook(cause.to_string());
            }

            /// Like `crash`, with the answer of the hook.
            fn crash_answer(&self, cause: &str) -> bool {
                let hook = self
                    .gadget
                    .crash_hook
                    .lock()
                    .expect("not poisoned")
                    .clone()
                    .expect("the host installed a crash hook");
                hook(cause.to_string())
            }

            /// How many shortcut signals arrived since the last call.
            fn take_shortcut_signals(&mut self) -> usize {
                std::iter::from_fn(|| self.shortcut_signals.try_recv().ok()).count()
            }

            /// Submit `change` on a thread of its own, as the drainer
            /// that a concurrent caller finds busy.
            fn submit_on_thread(
                &self,
                change: SlotChange,
                value: serde_json::Value,
            ) -> std::thread::JoinHandle<()> {
                let slot = Arc::clone(&self.slot);
                std::thread::spawn(move || slot.submit(change, value))
            }
        }

        fn setting(key: &str) -> SlotChange {
            SlotChange::Setting(key.to_string())
        }

        // ---------------------------------------------------
        // route_setting_key
        // ---------------------------------------------------

        #[test]
        fn an_enabled_key_routes_to_the_gadgets_switch() {
            assert_eq!(
                route_setting_key("enabled.clipboard"),
                Some(("clipboard", SlotChange::Enabled))
            );
        }

        #[test]
        fn a_gadget_key_routes_to_its_relative_setting() {
            assert_eq!(
                route_setting_key("gadgets.clipboard.retentionDays"),
                Some(("clipboard", setting("retentionDays")))
            );
        }

        #[test]
        fn a_gadget_key_splits_at_the_first_dot_after_the_gadget_id() {
            assert_eq!(
                route_setting_key("gadgets.clipboard.history.limit"),
                Some(("clipboard", setting("history.limit")))
            );
        }

        #[test]
        fn a_gadget_key_without_a_setting_routes_nowhere() {
            assert_eq!(route_setting_key("gadgets.clipboard"), None);
        }

        #[test]
        fn a_key_outside_the_gadget_namespaces_routes_nowhere() {
            assert_eq!(route_setting_key("globalShortcut"), None);
        }

        #[test]
        fn an_enabled_key_with_an_empty_id_routes_to_no_real_gadget() {
            assert_eq!(
                route_setting_key("enabled."),
                Some(("", SlotChange::Enabled))
            );
        }

        // ---------------------------------------------------
        // A panicking gadget
        // ---------------------------------------------------

        #[test]
        fn a_gadget_runs_its_setting_change_inside_a_recovery_scope() {
            let fixture = fixture(RecordingGadget::default(), true);

            fixture.slot.submit(setting("any"), json!(1));

            // The panic hook reads the scope to tell this recovered panic
            // from a crash.
            assert!(!crate::panics::is_recovering(), "the scope has ended");
            assert_eq!(
                *fixture.gadget.in_scope.lock().expect("not poisoned"),
                [true]
            );
        }

        #[test]
        fn a_panic_in_setting_changed_leaves_the_slot_delivering() {
            let fixture = fixture(
                RecordingGadget {
                    panic_on_setting: Some("boom"),
                    ..RecordingGadget::default()
                },
                true,
            );

            fixture.slot.submit(setting("boom"), json!(1));
            fixture.slot.submit(setting("after"), json!(2));

            assert_eq!(
                fixture.setting_changes(),
                vec![
                    ("boom".to_string(), json!(1)),
                    ("after".to_string(), json!(2))
                ]
            );
        }

        #[test]
        fn a_panic_in_setting_changed_writes_one_error_about_its_gadget() {
            let collector = Collector::new(true);
            let fixture = fixture_logging_to(
                RecordingGadget {
                    panic_on_setting: Some("boom"),
                    ..RecordingGadget::default()
                },
                true,
                collector.log(),
            );

            fixture.slot.submit(setting("boom"), json!(1));

            let records: Vec<_> = collector.records().into_iter().skip(1).collect();
            assert_eq!(records.len(), 1, "{records:#?}");
            assert_eq!(records[0].level, crate::console::Level::Error);
            assert_eq!(records[0].gadget.as_deref(), Some("recorder"));
            assert!(
                records[0].message.contains("gadget bug in setting_changed"),
                "{}",
                records[0].message
            );
        }

        #[test]
        fn a_panic_keeps_the_rest_of_its_batch() {
            let fixture = fixture(
                RecordingGadget {
                    panic_on_setting: Some("boom"),
                    ..RecordingGadget::default()
                },
                true,
            );

            // Queued together, so one drain handles all three in order.
            fixture.slot.dispatcher.enqueue(setting("boom"), json!(1));
            fixture.slot.dispatcher.enqueue(setting("after"), json!(2));
            fixture.slot.submit(setting("last"), json!(3));

            let keys: Vec<String> = fixture
                .setting_changes()
                .into_iter()
                .map(|(key, _)| key)
                .collect();
            assert_eq!(keys, ["boom", "after", "last"]);
        }

        // ---------------------------------------------------
        // deliver_setting_change
        // ---------------------------------------------------

        /// Two running slots, for gadgets `first` and `second`.
        fn two_slots() -> (Vec<GadgetSlot>, Arc<RecordingGadget>, Arc<RecordingGadget>) {
            let first = fixture(
                RecordingGadget {
                    id: "first",
                    ..RecordingGadget::default()
                },
                true,
            )
            .already_running();
            let second = fixture(
                RecordingGadget {
                    id: "second",
                    ..RecordingGadget::default()
                },
                true,
            )
            .already_running();
            let (first_gadget, second_gadget) =
                (Arc::clone(&first.gadget), Arc::clone(&second.gadget));
            let slots = [first.slot, second.slot]
                .into_iter()
                .map(|slot| Arc::into_inner(slot).expect("the fixture holds the only reference"))
                .collect();
            (slots, first_gadget, second_gadget)
        }

        #[test]
        fn a_change_goes_to_the_slot_of_its_gadget() {
            let (slots, first, second) = two_slots();

            deliver_setting_change(&slots, "gadgets.second.theme", json!("dark"));
            deliver_setting_change(&slots, "enabled.first", json!(false));

            assert_eq!(first.disables.load(Ordering::SeqCst), 1);
            assert!(
                first
                    .setting_changes
                    .lock()
                    .expect("not poisoned")
                    .is_empty()
            );
            assert_eq!(second.disables.load(Ordering::SeqCst), 0);
            assert_eq!(
                *second.setting_changes.lock().expect("not poisoned"),
                [("theme".to_string(), json!("dark"))]
            );
        }

        #[test]
        fn a_change_for_no_registered_gadget_is_ignored() {
            let (slots, first, second) = two_slots();

            deliver_setting_change(&slots, "gadgets.ghost.theme", json!("dark"));
            deliver_setting_change(&slots, "enabled.ghost", json!(false));
            deliver_setting_change(&slots, "globalShortcut", json!("Cmd+Space"));

            for gadget in [first, second] {
                assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
                assert!(
                    gadget
                        .setting_changes
                        .lock()
                        .expect("not poisoned")
                        .is_empty()
                );
            }
            assert!(slots.iter().all(GadgetSlot::is_active));
        }

        // ---------------------------------------------------
        // One caller at a time
        // ---------------------------------------------------

        #[test]
        fn switching_a_running_gadget_off_stops_it_and_signals_the_shortcut_reactor() {
            let mut f = fixture(RecordingGadget::default(), true).already_running();

            f.slot.submit(SlotChange::Enabled, json!(false));

            assert_eq!(f.disables(), 1);
            assert!(!f.slot.is_active());
            assert_eq!(f.take_shortcut_signals(), 1);
        }

        #[test]
        fn switching_a_stopped_gadget_on_starts_it_and_signals_the_shortcut_reactor() {
            let mut f = fixture(RecordingGadget::default(), false);

            f.slot.submit(SlotChange::Enabled, json!(true));

            assert_eq!(f.enables(), 1);
            assert!(f.slot.is_active());
            assert_eq!(f.take_shortcut_signals(), 1);
        }

        #[test]
        fn an_enabled_value_that_is_not_a_bool_counts_as_on() {
            let f = fixture(RecordingGadget::default(), false);

            f.slot.submit(SlotChange::Enabled, json!("yes"));

            assert_eq!(f.enables(), 1);
            assert!(f.slot.is_active());
        }

        #[test]
        fn a_failed_start_is_recorded_with_the_hosts_failures() {
            let gadget = RecordingGadget {
                fail_enable: true,
                ..RecordingGadget::default()
            };
            let f = fixture(gadget, false);

            f.slot.submit(SlotChange::Enabled, json!(true));

            assert!(!f.slot.is_active());
            assert_eq!(
                f.failures.snapshot().get("recorder").map(String::as_str),
                Some("no display")
            );
        }

        #[test]
        fn a_setting_change_reaches_the_gadget_by_its_relative_key() {
            let mut f = fixture(RecordingGadget::default(), true);

            f.slot.submit(setting("theme"), json!("dark"));

            assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
            assert_eq!(f.take_shortcut_signals(), 0);
        }

        #[test]
        fn setting_changes_arrive_in_the_order_they_were_made() {
            let f = fixture(RecordingGadget::default(), true);

            f.slot.submit(setting("theme"), json!("dark"));
            f.slot.submit(setting("limit"), json!(10));

            assert_eq!(
                f.setting_changes(),
                [
                    ("theme".to_string(), json!("dark")),
                    ("limit".to_string(), json!(10)),
                ]
            );
        }

        // ---------------------------------------------------
        // A second caller while a change is being delivered
        //
        // The drainer runs on its own thread and is held in the
        // gadget; the test thread is the second caller.
        // ---------------------------------------------------

        #[test]
        fn a_setting_changed_while_another_is_delivered_follows_it() {
            let (gadget, control) = RecordingGadget::default().with_setting_gate();
            let f = fixture(gadget, true);

            let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
            control.wait_until_started();
            f.slot.submit(setting("limit"), json!(10));
            control.release();
            drainer.join().expect("the drainer finishes");

            assert_eq!(
                f.setting_changes(),
                [
                    ("theme".to_string(), json!("dark")),
                    ("limit".to_string(), json!(10)),
                ]
            );
        }

        #[test]
        fn a_switch_off_while_the_gadget_starts_stops_it_afterwards() {
            let (gadget, control) = RecordingGadget::default().with_enable_gate();
            let f = fixture(gadget, false);

            let drainer = f.submit_on_thread(SlotChange::Enabled, json!(true));
            control.wait_until_started();
            f.slot.submit(SlotChange::Enabled, json!(false));
            control.release();
            drainer.join().expect("the drainer finishes");

            assert_eq!(f.enables(), 1);
            assert_eq!(f.disables(), 1);
            assert!(!f.slot.is_active());
        }

        // A switch and a setting change land in one queue; whichever
        // caller drains it must handle both kinds.

        #[test]
        fn a_setting_changed_while_the_gadget_starts_reaches_it() {
            let (gadget, control) = RecordingGadget::default().with_enable_gate();
            let f = fixture(gadget, false);

            let drainer = f.submit_on_thread(SlotChange::Enabled, json!(true));
            control.wait_until_started();
            f.slot.submit(setting("theme"), json!("dark"));
            control.release();
            drainer.join().expect("the drainer finishes");

            assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
        }

        #[test]
        fn a_retry_that_lands_while_a_setting_is_delivered_starts_the_gadget() {
            let (gadget, control) = RecordingGadget::default().with_setting_gate();
            let f = fixture(gadget, false);

            let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
            control.wait_until_started();
            f.slot.submit(SlotChange::Enabled, json!(true));
            control.release();
            drainer.join().expect("the drainer finishes");

            assert_eq!(f.enables(), 1);
            assert!(f.slot.is_active());
            assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
        }

        #[test]
        fn a_switch_off_that_lands_while_a_setting_is_delivered_stops_the_gadget() {
            let (gadget, control) = RecordingGadget::default().with_setting_gate();
            let f = fixture(gadget, true).already_running();

            let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
            control.wait_until_started();
            f.slot.submit(SlotChange::Enabled, json!(false));
            control.release();
            drainer.join().expect("the drainer finishes");

            assert_eq!(f.disables(), 1);
            assert!(!f.slot.is_active());
            assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
        }

        #[test]
        fn a_gadget_setting_named_like_the_switch_stays_a_setting() {
            let (gadget, control) = RecordingGadget::default().with_enable_gate();
            let f = fixture(gadget, false);

            let drainer = f.submit_on_thread(SlotChange::Enabled, json!(true));
            control.wait_until_started();
            f.slot.submit(setting("enabled.recorder"), json!(false));
            control.release();
            drainer.join().expect("the drainer finishes");

            assert!(f.slot.is_active());
            assert_eq!(f.disables(), 0);
            assert_eq!(
                f.setting_changes(),
                [("enabled.recorder".to_string(), json!(false))]
            );
        }

        #[test]
        fn the_shortcut_signal_follows_a_switch_applied_by_another_caller() {
            let (gadget, control) = RecordingGadget::default().with_setting_gate();
            let mut f = fixture(gadget, true).already_running();

            let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
            control.wait_until_started();
            f.slot.submit(SlotChange::Enabled, json!(false));
            let before_the_switch_applied = f.take_shortcut_signals();
            control.release();
            drainer.join().expect("the drainer finishes");

            assert_eq!(before_the_switch_applied, 0);
            assert_eq!(f.disables(), 1);
            assert_eq!(f.take_shortcut_signals(), 1);
        }

        // ---------------------------------------------------
        // Start and quit go through the slot
        // ---------------------------------------------------

        #[test]
        fn the_start_enables_a_gadget_that_is_switched_on() {
            let f = fixture(RecordingGadget::default(), true);

            f.slot.start();

            assert_eq!(f.enables(), 1);
        }

        #[test]
        fn a_switch_off_during_the_startup_enable_waits_for_it() {
            let (gadget, control) = RecordingGadget::default().with_enable_gate();
            let f = fixture(gadget, true);

            let starter = f.start_on_thread();
            control.wait_until_started();
            f.slot.submit(SlotChange::Enabled, json!(false));
            control.release();
            starter.join().expect("the starter finishes");

            assert_eq!(
                f.events(),
                ["enable-start", "enable-end", "disable-start", "disable-end"]
            );
            assert_eq!(f.max_in_flight(), 1);
        }

        #[test]
        fn a_switch_off_before_the_start_ran_is_not_undone_by_it() {
            let f = fixture(RecordingGadget::default(), true);

            f.slot.submit(SlotChange::Enabled, json!(false));
            f.slot.start();

            assert_eq!(f.enables(), 0);
        }

        #[test]
        fn off_on_and_start_enable_the_gadget_once() {
            let f = fixture(RecordingGadget::default(), true);

            f.slot.submit(SlotChange::Enabled, json!(false));
            f.slot.submit(SlotChange::Enabled, json!(true));
            f.slot.start();

            assert_eq!(f.enables(), 1);
        }

        #[test]
        fn a_failed_start_is_recorded_and_signals_the_reactor() {
            let mut f = fixture(
                RecordingGadget {
                    fail_enable: true,
                    ..RecordingGadget::default()
                },
                true,
            );

            f.slot.start();

            assert!(!f.slot.is_active());
            assert_eq!(f.failures.snapshot().len(), 1);
            assert_eq!(f.take_shortcut_signals(), 1);
        }

        /// A recorder with the test-only notes view, and the view's notes.
        fn with_notes_view(
            gadget: RecordingGadget,
        ) -> (RecordingGadget, Arc<crate::views::native::tests::Notes>) {
            let notes = crate::views::native::tests::Notes::with(&["milk"]);
            let host = crate::views::ViewHost::<crate::views::native::tests::NotesView>::new(
                Arc::clone(&notes),
            );
            (gadget.with_views(Arc::new(host)), notes)
        }

        /// Open the notes view on the slot's lane; its sink's receiver.
        fn open_notes(
            slot: &GadgetSlot,
        ) -> tokio::sync::mpsc::UnboundedReceiver<crate::views::ViewMessage> {
            let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
            slot.view_sessions()
                .expect("a running native gadget has sessions")
                .open(crate::views::native::tests::request("notes", ""), sink)
                .expect("opens");
            assert!(matches!(
                next_view_message(&mut messages),
                crate::views::ViewMessage::Update { .. }
            ));
            messages
        }

        fn next_view_message(
            messages: &mut tokio::sync::mpsc::UnboundedReceiver<crate::views::ViewMessage>,
        ) -> crate::views::ViewMessage {
            crate::runtime::block_on(async {
                tokio::time::timeout(GATE_TIMEOUT, messages.recv())
                    .await
                    .expect("a message comes")
                    .expect("the lane keeps the channel open")
            })
        }

        #[test]
        fn a_native_gadgets_views_run_while_it_runs_and_close_before_its_disable() {
            let (gadget, notes) = with_notes_view(RecordingGadget::default());
            let f = fixture(gadget, true);
            assert!(f.slot.views().is_empty(), "no views before the start");
            assert!(f.slot.view_sessions().is_none());

            f.slot.start();
            assert_eq!(f.slot.views()[0].name, "notes");
            assert_eq!(
                claimed_prefixes(&f.slot).len(),
                1,
                "the view's prefix routes"
            );
            let mut messages = open_notes(&f.slot);
            notes.take_log();

            f.slot.submit(SlotChange::Enabled, json!(false));

            assert!(matches!(
                next_view_message(&mut messages),
                crate::views::ViewMessage::Ended {
                    reason: crate::views::EndReason::Disabled,
                    ..
                }
            ));
            assert_eq!(notes.take_log(), ["close"]);
            assert_eq!(f.disables(), 1);
            assert!(f.slot.views().is_empty());
            assert!(f.slot.view_sessions().is_none());
        }

        /// Opens the notes view and holds its next call: the session's
        /// receiver, and the sender that releases the call.
        fn hold_a_notes_call(
            slot: &GadgetSlot,
            notes: &crate::views::native::tests::Notes,
        ) -> (
            tokio::sync::mpsc::UnboundedReceiver<crate::views::ViewMessage>,
            std_mpsc::Sender<()>,
        ) {
            let sessions = slot
                .view_sessions()
                .expect("a running native gadget has sessions");
            let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
            let id = sessions
                .open(crate::views::native::tests::request("notes", ""), sink)
                .expect("opens");
            next_view_message(&mut messages);
            let (entered, release) = notes.hold_next_update();
            sessions.send(id, crate::views::UiEvent::Query("m".into()), None);
            entered.recv_timeout(GATE_TIMEOUT).expect("the call runs");
            (messages, release)
        }

        #[test]
        fn a_switch_off_while_a_native_views_call_runs_skips_the_gadgets_disable() {
            let (gadget, notes) = with_notes_view(RecordingGadget::default());
            let f = fixture(gadget, true).with_native_views_wait(std::time::Duration::ZERO);
            f.slot.start();
            let (_messages, release) = hold_a_notes_call(&f.slot, &notes);

            f.slot.submit(SlotChange::Enabled, json!(false));

            assert_eq!(f.disables(), 0, "no disable beside the view's call");
            assert!(!f.slot.running.load(Ordering::SeqCst));
            release.send(()).expect("the call waits");
        }

        #[test]
        fn quit_while_a_native_views_call_runs_skips_the_gadgets_disable() {
            let (gadget, notes) = with_notes_view(RecordingGadget::default());
            let f = fixture(gadget, true);
            f.slot.start();
            let (_messages, release) = hold_a_notes_call(&f.slot, &notes);

            disable_slots_within(std::slice::from_ref(&*f.slot), std::time::Duration::ZERO);

            assert_eq!(
                f.gadget.teardown_calls().len(),
                1,
                "begin_shutdown only: {:?}",
                f.gadget.teardown_calls()
            );
            release.send(()).expect("the call waits");
        }

        #[test]
        fn a_native_gadget_that_fails_to_start_gets_no_views() {
            let (mut gadget, _notes) = with_notes_view(RecordingGadget::default());
            gadget.fail_enable = true;
            let f = fixture(gadget, true);
            f.slot.start();
            assert!(f.slot.view_sessions().is_none());
        }

        #[test]
        fn quit_ends_a_native_gadgets_views_and_closes_them_before_its_disable() {
            let (gadget, notes) = with_notes_view(RecordingGadget::default());
            let f = fixture(gadget, true);
            f.slot.start();
            let mut messages = open_notes(&f.slot);
            notes.take_log();

            disable_slots(std::slice::from_ref(&*f.slot));

            assert!(matches!(
                next_view_message(&mut messages),
                crate::views::ViewMessage::Ended {
                    reason: crate::views::EndReason::Disabled,
                    ..
                }
            ));
            assert_eq!(notes.take_log(), ["close"]);
            assert_eq!(
                f.gadget.teardown_calls().len(),
                2,
                "begin_shutdown, disable_by"
            );
            assert!(f.slot.view_sessions().is_none());
        }

        #[test]
        fn quit_closes_the_views_of_a_native_gadget_without_a_disable() {
            let (gadget, notes) = with_notes_view(RecordingGadget::default().without_disable());
            let f = fixture(gadget, true);
            f.slot.start();
            let _messages = open_notes(&f.slot);
            notes.take_log();

            disable_slots(std::slice::from_ref(&*f.slot));

            assert_eq!(notes.take_log(), ["close"]);
        }

        #[test]
        fn quit_waits_for_an_enable_in_flight_and_then_disables() {
            let (gadget, control) = RecordingGadget::default().with_enable_gate();
            let f = fixture(gadget, false);

            let enabler = f.submit_on_thread(SlotChange::Enabled, json!(true));
            control.wait_until_started();
            let slot = Arc::clone(&f.slot);
            let (quit_done, quit_finished) = std_mpsc::channel();
            let quitter = std::thread::spawn(move || {
                disable_slots(std::slice::from_ref(&*slot));
                quit_done.send(()).expect("the test waits for the quit");
            });
            // The quit has begun once the slot takes no more changes; it
            // then waits for the lifecycle lock the enable holds.
            wait_until("the quit begins", || {
                f.slot.shutting_down.load(Ordering::SeqCst)
            });
            assert!(
                quit_finished.try_recv().is_err(),
                "the quit waits for the enable in flight"
            );
            control.release();
            quit_finished
                .recv_timeout(GATE_TIMEOUT)
                .expect("the quit did not finish within 10 s");
            enabler.join().expect("the enabler finishes");
            quitter.join().expect("the quit finishes");

            assert_eq!(
                f.events(),
                ["enable-start", "enable-end", "disable-start", "disable-end"]
            );
            assert_eq!(f.max_in_flight(), 1);
        }

        #[test]
        fn nothing_starts_after_quit() {
            let f = fixture(RecordingGadget::default(), false);

            disable_slots(std::slice::from_ref(&*f.slot));
            f.slot.submit(SlotChange::Enabled, json!(true));
            f.slot.start();

            assert_eq!(f.enables(), 0);
        }

        #[test]
        fn quit_before_the_start_ran_calls_no_disable() {
            let f = fixture(RecordingGadget::default(), true);

            disable_slots(std::slice::from_ref(&*f.slot));
            f.slot.start();

            assert_eq!(f.disables(), 0);
            assert_eq!(f.enables(), 0);
        }

        #[test]
        fn quit_begins_every_shutdown_before_any_gadget_is_disabled_under_one_deadline() {
            let first = fixture(RecordingGadget::default(), true).already_running();
            let second = fixture(
                RecordingGadget {
                    id: "second",
                    ..RecordingGadget::default()
                },
                true,
            )
            .already_running();
            let (one, two) = (Arc::clone(&first.gadget), Arc::clone(&second.gadget));
            let slots: Vec<GadgetSlot> = [first, second]
                .into_iter()
                .map(|fixture| {
                    Arc::try_unwrap(fixture.slot)
                        .unwrap_or_else(|_| panic!("the fixture holds the only slot handle"))
                })
                .collect();

            disable_slots(&slots);

            let (a, b) = (one.teardown_calls(), two.teardown_calls());
            let names =
                |calls: &[(&'static str, usize)]| calls.iter().map(|c| c.0).collect::<Vec<_>>();
            assert_eq!(names(&a), ["begin_shutdown", "disable_by"]);
            assert_eq!(names(&b), ["begin_shutdown", "disable_by"]);
            let (da, db) = (
                one.deadline
                    .lock()
                    .expect("not poisoned")
                    .expect("a deadline"),
                two.deadline
                    .lock()
                    .expect("not poisoned")
                    .expect("a deadline"),
            );
            assert_eq!(da, db, "one shared deadline");
            let latest_begin = a[0].1.max(b[0].1);
            let earliest_disable = a[1].1.min(b[1].1);
            assert!(
                latest_begin < earliest_disable,
                "every shutdown begins before the first disable: {a:?} {b:?}"
            );
        }

        /// Slots for `count` running gadgets that do not stop until they are cut.
        fn stuck_slots(count: usize) -> (Vec<GadgetSlot>, Vec<Arc<RecordingGadget>>) {
            let fixtures: Vec<Fixture> = (0..count)
                .map(|_| {
                    fixture(RecordingGadget::default().stuck_until_cut(), true).already_running()
                })
                .collect();
            let gadgets = fixtures.iter().map(|f| Arc::clone(&f.gadget)).collect();
            let slots = fixtures
                .into_iter()
                .map(|f| {
                    Arc::try_unwrap(f.slot)
                        .unwrap_or_else(|_| panic!("the fixture holds the only slot handle"))
                })
                .collect();
            (slots, gadgets)
        }

        #[test]
        fn quit_cuts_every_stuck_gadget_at_the_deadline_without_waiting_for_the_others() {
            let (slots, gadgets) = stuck_slots(3);

            disable_slots_within(&slots, std::time::Duration::from_millis(20));

            for gadget in &gadgets {
                assert!(
                    gadget.ended_cut.load(Ordering::SeqCst),
                    "the cut came before the wait of this gadget ended"
                );
                let deadline = gadget
                    .deadline
                    .lock()
                    .expect("not poisoned")
                    .expect("a deadline");
                let cuts = gadget.cut_times();
                assert_eq!(cuts.len(), 1, "one cut per gadget");
                assert!(cuts[0] >= deadline, "no cut before the deadline");
            }
        }

        #[test]
        fn quit_cuts_nothing_when_every_gadget_stops_before_the_deadline() {
            let first = fixture(RecordingGadget::default(), true).already_running();
            let second = fixture(
                RecordingGadget {
                    id: "second",
                    ..RecordingGadget::default()
                },
                true,
            )
            .already_running();
            let gadgets = [Arc::clone(&first.gadget), Arc::clone(&second.gadget)];
            let slots: Vec<GadgetSlot> = [first, second]
                .into_iter()
                .map(|f| Arc::try_unwrap(f.slot).unwrap_or_else(|_| panic!("one handle")))
                .collect();
            let (done, finished) = std_mpsc::channel();

            let quitter = std::thread::spawn(move || {
                disable_slots_within(&slots, std::time::Duration::from_secs(60));
                done.send(()).expect("the test waits for the quit");
            });

            finished
                .recv_timeout(GATE_TIMEOUT)
                .expect("the quit does not wait for the deadline of a gadget that stopped");
            quitter.join().expect("the quit finishes");
            assert!(gadgets.iter().all(|g| g.cut_times().is_empty()));
        }

        #[test]
        fn quit_cuts_neither_a_gadget_that_is_off_nor_one_with_nothing_to_disable() {
            let off = fixture(RecordingGadget::default().stuck_until_cut(), false);
            let plain = fixture(
                RecordingGadget {
                    id: "plain",
                    ..RecordingGadget::default().without_disable()
                },
                true,
            )
            .already_running();
            let busy = fixture(
                RecordingGadget {
                    id: "busy",
                    ..RecordingGadget::default().stuck_until_cut()
                },
                true,
            )
            .already_running();
            let gadgets = [
                Arc::clone(&off.gadget),
                Arc::clone(&plain.gadget),
                Arc::clone(&busy.gadget),
            ];
            let slots: Vec<GadgetSlot> = [off, plain, busy]
                .into_iter()
                .map(|f| Arc::try_unwrap(f.slot).unwrap_or_else(|_| panic!("one handle")))
                .collect();

            disable_slots_within(&slots, std::time::Duration::from_millis(20));

            assert_eq!(gadgets[0].cut_times().len(), 0, "off");
            assert_eq!(gadgets[1].cut_times().len(), 0, "nothing to disable");
            assert_eq!(gadgets[2].cut_times().len(), 1, "stuck");
        }

        /// The slots of `fixtures`, owned, for a quit over several gadgets.
        fn owned_slots(fixtures: Vec<Fixture>) -> Vec<GadgetSlot> {
            fixtures
                .into_iter()
                .map(|fixture| {
                    Arc::try_unwrap(fixture.slot)
                        .unwrap_or_else(|_| panic!("the fixture holds the only slot handle"))
                })
                .collect()
        }

        /// A running gadget that panics as `gadget` says, and a running one
        /// after it that does not.
        fn quit_after_a_panicking_gadget(
            gadget: RecordingGadget,
        ) -> (Arc<RecordingGadget>, Arc<RecordingGadget>, Vec<GadgetSlot>) {
            let panicking = fixture(gadget, true).already_running();
            let next = fixture(
                RecordingGadget {
                    id: "next",
                    ..RecordingGadget::default()
                },
                true,
            )
            .already_running();
            let (one, two) = (Arc::clone(&panicking.gadget), Arc::clone(&next.gadget));
            (one, two, owned_slots(vec![panicking, next]))
        }

        #[test]
        fn a_panic_in_disable_leaves_the_quit_to_the_other_gadgets() {
            let (panicking, next, slots) = quit_after_a_panicking_gadget(RecordingGadget {
                panic_on_disable: true,
                ..RecordingGadget::default()
            });

            disable_slots(&slots);

            assert_eq!(panicking.disables.load(Ordering::SeqCst), 1);
            assert_eq!(next.disables.load(Ordering::SeqCst), 1);
        }

        #[test]
        fn a_panic_in_begin_shutdown_leaves_the_quit_to_every_gadget() {
            let (panicking, next, slots) = quit_after_a_panicking_gadget(RecordingGadget {
                panic_on_begin_shutdown: true,
                ..RecordingGadget::default()
            });

            disable_slots(&slots);

            let names = |gadget: &RecordingGadget| {
                gadget
                    .teardown_calls()
                    .iter()
                    .map(|call| call.0)
                    .collect::<Vec<_>>()
            };
            assert_eq!(names(&next), ["begin_shutdown", "disable_by"]);
            assert_eq!(names(&panicking), ["begin_shutdown", "disable_by"]);
            assert_eq!(panicking.disables.load(Ordering::SeqCst), 1);
        }

        #[test]
        fn a_panic_during_quit_writes_one_error_about_its_gadget() {
            let collector = Collector::new(true);
            let f = fixture_logging_to(
                RecordingGadget {
                    panic_on_disable: true,
                    ..RecordingGadget::default()
                },
                true,
                collector.log(),
            )
            .already_running();

            disable_slots(std::slice::from_ref(&*f.slot));

            let records: Vec<_> = collector
                .records()
                .into_iter()
                .filter(|record| record.target == "gadget.disable")
                .collect();
            assert_eq!(records.len(), 1, "{records:#?}");
            assert_eq!(records[0].level, crate::console::Level::Error);
            assert_eq!(records[0].gadget.as_deref(), Some("recorder"));
            assert!(
                records[0].message.contains("gadget bug in disable"),
                "{}",
                records[0].message
            );
        }

        #[test]
        fn switching_a_gadget_off_cuts_its_start_before_it_waits_for_the_lifecycle() {
            let (gadget, gate) = RecordingGadget::default().with_enable_gate();
            let f = fixture(gadget, true);
            let starting = {
                let slot = Arc::clone(&f.slot);
                std::thread::spawn(move || slot.start())
            };
            gate.wait_until_started();

            f.slot
                .submit(SlotChange::Enabled, serde_json::Value::Bool(false));

            let calls: Vec<&str> = f.gadget.teardown_calls().iter().map(|c| c.0).collect();
            assert_eq!(calls, ["abort_start"], "while enable() still runs");
            gate.release();
            starting.join().expect("the start thread ends");
        }

        #[test]
        fn a_pending_off_cuts_the_start_that_runs() {
            let f = fixture(RecordingGadget::default(), true);
            f.slot.dispatcher.enqueue(SlotChange::Enabled, json!(false));

            f.slot.cut_start_for_pending_off();

            let calls: Vec<&str> = f.gadget.teardown_calls().iter().map(|c| c.0).collect();
            assert_eq!(calls, ["abort_start"]);
        }

        #[test]
        fn a_switch_back_on_queued_after_the_off_keeps_the_start() {
            let f = fixture(RecordingGadget::default(), true);
            f.slot.dispatcher.enqueue(SlotChange::Enabled, json!(false));
            f.slot.dispatcher.enqueue(SlotChange::Enabled, json!(true));

            f.slot.cut_start_for_pending_off();

            assert!(f.gadget.teardown_calls().is_empty());
        }

        #[test]
        fn an_off_a_drain_already_took_cuts_nothing() {
            let f = fixture(RecordingGadget::default(), true);

            f.slot.cut_start_for_pending_off();

            assert!(f.gadget.teardown_calls().is_empty());
        }

        #[test]
        fn a_switch_off_is_queued_before_the_start_is_cut() {
            let (gadget, gate) = RecordingGadget::default().with_enable_gate();
            let f = fixture(gadget, true);
            let starting = f.start_on_thread();
            gate.wait_until_started();

            f.slot.submit(SlotChange::Enabled, json!(false));

            assert_eq!(
                f.slot.dispatcher.pending(&SlotChange::Enabled),
                Some(json!(false)),
                "the start's drain has not reached the off yet"
            );
            gate.release();
            starting.join().expect("the start thread ends");
        }

        #[test]
        fn quit_disables_a_running_gadget_once_and_skips_one_that_is_off() {
            let running = fixture(RecordingGadget::default(), true);
            running.slot.start();
            let off = fixture(RecordingGadget::default(), false);

            disable_slots(std::slice::from_ref(&*running.slot));
            disable_slots(std::slice::from_ref(&*off.slot));

            assert_eq!(running.disables(), 1);
            assert_eq!(off.disables(), 0);
        }

        #[test]
        fn quit_does_not_wait_for_a_gadget_with_nothing_to_disable() {
            let (gadget, control) = RecordingGadget::default()
                .without_disable()
                .with_enable_gate();
            let f = fixture(gadget, true);

            let starter = f.start_on_thread();
            control.wait_until_started();
            disable_slots(std::slice::from_ref(&*f.slot));
            control.release();
            starter.join().expect("the starter finishes");
            f.slot.submit(SlotChange::Enabled, json!(true));

            assert_eq!(f.disables(), 0);
            assert_eq!(f.enables(), 1, "nothing starts after the quit");
        }

        #[test]
        fn a_gadget_panic_does_not_block_a_later_switch_or_the_quit() {
            let f = fixture(
                RecordingGadget {
                    panic_on_setting: Some("boom"),
                    ..RecordingGadget::default()
                },
                true,
            );
            f.slot.start();
            f.slot.submit(setting("boom"), json!(1));

            f.slot.submit(SlotChange::Enabled, json!(false));
            disable_slots(std::slice::from_ref(&*f.slot));

            assert_eq!(f.disables(), 1, "the switch still disables the gadget");
        }

        #[test]
        fn a_crash_during_quit_changes_nothing() {
            let f = fixture(RecordingGadget::default(), true);
            f.slot.start();
            disable_slots(std::slice::from_ref(&*f.slot));

            f.crash("unreachable");

            assert!(f.crashes.snapshot().is_empty());
            assert_eq!(f.store.get("enabled.recorder"), Some(json!(true)));
        }

        // ---------------------------------------------------
        // A crashed gadget is turned off
        // ---------------------------------------------------

        #[test]
        fn a_crash_turns_the_gadget_off_and_stores_the_switch() {
            let mut f = fixture(RecordingGadget::default(), true);

            f.crash("call the gadget's search(): wasm trap: unreachable");

            assert!(!f.slot.is_active());
            assert_eq!(f.store.get("enabled.recorder"), Some(json!(false)));
            assert_eq!(f.store.save_count(), 1, "the switch is saved at once");
            assert_eq!(f.store.notified(), ["enabled.recorder"]);
            assert_eq!(
                f.crashes.snapshot().get("recorder").map(String::as_str),
                Some("call the gadget's search(): wasm trap: unreachable")
            );
            assert_eq!(f.take_shortcut_signals(), 1, "its shortcuts are dropped");
        }

        #[test]
        fn the_hook_answers_whether_it_turned_the_gadget_off() {
            let f = fixture(RecordingGadget::default(), true);

            assert!(
                f.crash_answer("unreachable"),
                "the first crash turns it off"
            );
            assert!(!f.crash_answer("unreachable"), "it is already off");
            let quitting = fixture(RecordingGadget::default(), true);
            disable_slots(std::slice::from_ref(&*quitting.slot));
            assert!(
                !quitting.crash_answer("unreachable"),
                "quit leaves the switch"
            );
        }

        #[test]
        fn the_echo_of_the_crash_write_keeps_the_note_and_calls_no_disable() {
            let f = fixture(RecordingGadget::default(), true);
            f.crash("unreachable");

            f.slot.submit(SlotChange::Enabled, json!(false));

            assert_eq!(f.disables(), 0, "the crashed instance is already gone");
            assert_eq!(f.crashes.snapshot().len(), 1);
        }

        #[test]
        fn a_crash_of_a_gadget_the_user_turned_off_records_nothing() {
            let f = fixture(RecordingGadget::default(), false);

            f.crash("unreachable");

            assert!(f.crashes.snapshot().is_empty());
            assert_eq!(f.store.get("enabled.recorder"), Some(json!(true)));
            assert_eq!(f.store.save_count(), 0);
        }

        #[test]
        fn switching_a_crashed_gadget_on_clears_the_note_and_starts_it_again() {
            let f = fixture(RecordingGadget::default(), true);
            f.crash("unreachable");

            f.slot.submit(SlotChange::Enabled, json!(true));

            assert!(f.slot.is_active());
            assert_eq!(f.enables(), 1);
            assert!(f.crashes.snapshot().is_empty());
        }

        #[test]
        fn a_failed_save_at_a_crash_is_written_to_the_console() {
            let collector = Collector::new(true);
            let f = fixture_with(
                RecordingGadget::default(),
                true,
                collector.log(),
                MemorySettings::with_keys(&["enabled.recorder"]).failing_save(),
            );

            f.crash("unreachable");

            let warning = collector
                .records()
                .into_iter()
                .find(|record| record.target == "gadget.crash")
                .expect("the failed save is written to the console");
            assert_eq!(warning.level, crate::console::Level::Warn);
            assert!(warning.message.contains("disk full"), "{}", warning.message);
            assert_eq!(warning.gadget.as_deref(), Some("recorder"));
        }

        #[test]
        fn a_failed_save_still_turns_the_gadget_off() {
            let f = fixture_on_store(
                RecordingGadget::default(),
                true,
                MemorySettings::with_keys(&["enabled.recorder"]).failing_save(),
            );

            f.crash("unreachable");

            assert!(!f.slot.is_active());
            assert_eq!(f.store.get("enabled.recorder"), Some(json!(false)));
            assert_eq!(f.crashes.snapshot().len(), 1);
            assert_eq!(f.store.save_count(), 1, "the save was tried once");
            assert!(
                f.store
                    .entries()
                    .contains(&("enabled.recorder".to_string(), json!(false))),
                "the next save writes the switch the failed one held in memory"
            );
        }
    }
}

// =========================================================
// Tests: what the host asks of `HostServices`
// =========================================================

#[cfg(test)]
mod host_services_tests {
    use std::sync::Mutex;

    use super::tests::{MockGadget, scored_entry};
    use super::*;
    use crate::caps::{CapRequest, OpenerPermissions};
    use crate::commands::types::{
        Action, CatalogEntry, EntryActions, InlineAnswer, InlineOffer, NativeOutcome, ViewRequest,
    };
    use crate::gadgets::{ErasedSearch, GadgetShortcut};
    use crate::host::testing::RecordingHost;
    use crate::settings::FileSettingsStore;
    use crate::settings::notifier::SettingsNotifier;

    /// A gadget that declares one shortcut and answers its press with a
    /// fixed `NativeOutcome`.
    struct ShortcutGadget {
        id: &'static str,
        on_press: Mutex<Option<NativeOutcome>>,
    }

    impl ErasedSearch for ShortcutGadget {
        fn entries(&self) -> Vec<CatalogEntry> {
            vec![]
        }

        fn search(&self, _query: &str, _matched_prefix: Option<&str>) -> Option<GadgetResponse> {
            None
        }

        fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for ShortcutGadget {
        fn id(&self) -> &str {
            self.id
        }

        fn shortcuts(&self) -> Vec<GadgetShortcut> {
            vec![GadgetShortcut {
                id: "open".into(),
                label: "Open the thing".into(),
                default_shortcut: "Alt+T".into(),
                settings_key: "openShortcut".into(),
            }]
        }

        fn handle_shortcut(&self, _shortcut_id: &str) -> anyhow::Result<NativeOutcome> {
            self.on_press
                .lock()
                .expect("not poisoned")
                .take()
                .ok_or_else(|| anyhow::anyhow!("no answer configured"))
        }
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        store: Arc<dyn SettingsStore>,
        services: Arc<RecordingHost>,
        host: GadgetHost,
    }

    fn fixture() -> Fixture {
        fixture_in(tempfile::tempdir().expect("tempdir"))
    }

    /// A fixture over `dir`: its `settings.json`, if a run left one, is
    /// what the host reads.
    fn fixture_in(dir: tempfile::TempDir) -> Fixture {
        let store: Arc<dyn SettingsStore> = Arc::new(
            FileSettingsStore::open(dir.path().join("settings.json")).expect("opens settings"),
        );
        let notifier = SettingsNotifier::new();
        let frecency = Arc::new(
            FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("opens frecency"),
        );
        let services = Arc::new(RecordingHost::rooted_at(dir.path()));
        let host = GadgetHost::new(Arc::clone(&store), frecency);
        Fixture {
            _dir: dir,
            store,
            services,
            host,
        }
    }

    impl Fixture {
        fn services(&self) -> Arc<dyn HostServices> {
            Arc::clone(&self.services) as Arc<dyn HostServices>
        }

        fn add_gadget(&mut self, gadget: Arc<dyn Gadget>) {
            self.add_gadget_of_kind(gadget, GadgetSourceKind::Builtin);
        }

        fn add_gadget_of_kind(&mut self, gadget: Arc<dyn Gadget>, kind: GadgetSourceKind) {
            let (shortcut_signal, _unread) = mpsc::channel(1);
            self.host.slots.push(GadgetSlot::new(
                gadget,
                kind,
                SlotLinks {
                    failures: Arc::new(EnableFailures::default()),
                    crashes: Arc::new(CrashNotes::default()),
                    problems: Arc::new(ProblemNotes::default()),
                    status: Arc::new(StatusAnnouncer::default()),
                    store: Arc::clone(&self.store),
                    shortcut_signal,
                    bundled_dev_ids: Arc::clone(&self.host.bundled_dev_ids),
                    refresh: Arc::clone(&self.host.refresh),
                },
                Collector::new(false).log(),
            ));
        }

        fn context(&self) -> ProvisioningContext {
            let notifier = SettingsNotifier::new();
            ProvisioningContext {
                services: self.services(),
                store: Arc::clone(&self.store),
                frecency: Arc::clone(&self.host.frecency),
                icon_cache: Arc::new(IconCache::new(self._dir.path().join("icons"))),
                metadata_service: Arc::new(
                    WebsiteMetadataService::new(self._dir.path().join("metadata"), &notifier, 30)
                        .expect("metadata service"),
                ),
            }
        }
    }

    // -------------------------------------------------------
    // A registered gadget that crashes
    // -------------------------------------------------------

    /// A gadget that hands the crash hook the host installed to the test
    /// and reports each `enable()`.
    struct CrashingGadget {
        hook: Arc<std::sync::Mutex<Option<crate::gadgets::CrashHook>>>,
        notes: Arc<std::sync::Mutex<Option<crate::gadget_status::HostNotes>>>,
        enables: Arc<std::sync::atomic::AtomicUsize>,
        enabled: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
    }

    /// What the test keeps of a [`CrashingGadget`] the host owns.
    struct CrashingProbe {
        hook: Arc<std::sync::Mutex<Option<crate::gadgets::CrashHook>>>,
        notes: Arc<std::sync::Mutex<Option<crate::gadget_status::HostNotes>>>,
        enables: Arc<std::sync::atomic::AtomicUsize>,
        enabled: std::sync::mpsc::Receiver<()>,
    }

    fn crashing_gadget() -> (CrashingGadget, CrashingProbe) {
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
        fn crash(&self, cause: &str) -> bool {
            let hook = self
                .hook
                .lock()
                .expect("not poisoned")
                .clone()
                .expect("the host installed a crash hook");
            hook(cause.to_string())
        }

        fn enables(&self) -> usize {
            self.enables.load(Ordering::SeqCst)
        }
    }

    impl ErasedSearch for CrashingGadget {
        fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for CrashingGadget {
        fn id(&self) -> &str {
            "crasher"
        }

        fn enable(&self) -> anyhow::Result<()> {
            self.enables.fetch_add(1, Ordering::SeqCst);
            crate::best_effort::discard(
                self.enabled.lock().expect("not poisoned").send(()),
                "a test that does not wait for the start drops the receiver",
            );
            Ok(())
        }

        fn set_crash_hook(&self, hook: crate::gadgets::CrashHook) {
            *self.hook.lock().expect("not poisoned") = Some(hook);
        }

        fn set_host_notes(&self, notes: crate::gadget_status::HostNotes) {
            *self.notes.lock().expect("not poisoned") = Some(notes);
        }
    }

    /// Registers a [`CrashingGadget`] on the host of `fixture`.
    fn register_crasher(fixture: &mut Fixture) -> CrashingProbe {
        let (gadget, probe) = crashing_gadget();
        fixture
            .host
            .register_with_caps(
                "crasher",
                vec![],
                &fixture.context(),
                None,
                move |_caps| Ok(gadget),
                GadgetSourceKind::Builtin,
            )
            .expect("registers");
        probe
    }

    #[test]
    fn every_gadget_gets_a_handle_for_the_hosts_notes_about_it() {
        let mut fixture = fixture();
        let probe = register_crasher(&mut fixture);
        let notes = probe
            .notes
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host handed the gadget its notes");

        notes.set(
            crate::gadget_status::HostNoteKind::SlowCall,
            "Its calls are slow",
        );
        let shown: Vec<String> = fixture
            .host
            .host_notes()
            .remove("crasher")
            .unwrap_or_default()
            .into_iter()
            .map(|note| note.text)
            .collect();
        assert_eq!(shown, ["Its calls are slow"]);
    }

    #[test]
    fn a_registered_gadget_that_crashes_is_off_in_the_store_and_noted_by_the_host() {
        let mut fixture = fixture();
        let probe = register_crasher(&mut fixture);
        fixture
            .store
            .set("enabled.crasher", serde_json::json!(true));

        assert!(probe.crash("wasm trap: unreachable"));

        assert_eq!(
            fixture.host.crashes().get("crasher").map(String::as_str),
            Some("wasm trap: unreachable")
        );
        assert_eq!(
            fixture.store.get("enabled.crasher"),
            Some(serde_json::json!(false))
        );
        assert!(fixture.host.enable_failures().is_empty());
    }

    /// A gadget that claims the prefix `!`, reports that its `enable()`
    /// began, and ends it only when the test releases it.
    struct GatedStart {
        id: &'static str,
        entered: std::sync::Mutex<std::sync::mpsc::Sender<()>>,
        release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    }

    impl ErasedSearch for GatedStart {
        fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for GatedStart {
        fn id(&self) -> &str {
            self.id
        }

        fn search_prefixes(&self) -> Arc<[String]> {
            Arc::from(["!".to_owned()])
        }

        fn enable(&self) -> anyhow::Result<()> {
            crate::best_effort::discard(
                self.entered.lock().expect("not poisoned").send(()),
                "the test listens until both gadgets began",
            );
            self.release
                .lock()
                .expect("not poisoned")
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the test releases the start");
            Ok(())
        }
    }

    #[test]
    fn at_launch_the_gadget_loaded_first_owns_a_shared_prefix_whichever_start_ends_first() {
        let mut fixture = fixture();
        let (entered_tx, entered) = std::sync::mpsc::channel();
        let mut releases = Vec::new();
        for id in ["first", "second"] {
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            releases.push(release_tx);
            fixture.add_gadget(Arc::new(GatedStart {
                id,
                entered: std::sync::Mutex::new(entered_tx.clone()),
                release: std::sync::Mutex::new(release_rx),
            }));
        }
        let (started_tx, started) = std::sync::mpsc::channel();
        for slot in &fixture.host.slots {
            let started_tx = started_tx.clone();
            slot.status.set_on_change(move || {
                crate::best_effort::discard(started_tx.send(()), "the test listens");
            });
        }
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let host = Arc::new(fixture.host);
        host.start_gadgets();
        let wait = std::time::Duration::from_secs(10);
        for _ in 0..2 {
            entered.recv_timeout(wait).expect("both starts began");
        }

        // The second gadget's start ends first.
        releases[1].send(()).expect("the start waits");
        started.recv_timeout(wait).expect("the second one runs");
        releases[0].send(()).expect("the start waits");
        started.recv_timeout(wait).expect("the first one runs");

        let (owner, _) = find_prefix_match(&host.slots, "!x").expect("someone owns it");
        assert_eq!(owner.id(), "first");
        host.disable_all();
    }

    /// A host with a user gadget that started first and a development
    /// gadget called `calculator` that started second, both claiming `=`,
    /// with `listed` as the ids of `gadgets/bundled.toml`.
    fn host_where_a_user_gadget_started_before_the_calculator(listed: &[&str]) -> GadgetHost {
        let mut fixture = fixture();
        fixture.add_gadget_of_kind(
            Arc::new(MockGadget::new("early").with_prefixes(&["="])),
            GadgetSourceKind::User,
        );
        fixture.add_gadget_of_kind(
            Arc::new(MockGadget::new("calculator").with_prefixes(&["="])),
            GadgetSourceKind::Dev,
        );
        fixture.host.slots[0].start_order.store(1, Ordering::SeqCst);
        fixture.host.slots[1].start_order.store(2, Ordering::SeqCst);
        fixture
            .host
            .set_bundled_dev_ids(listed.iter().map(|id| (*id).to_owned()).collect());
        fixture.host
    }

    #[test]
    fn a_listed_development_gadget_keeps_its_prefix_against_a_user_gadget_that_started_first() {
        let host = host_where_a_user_gadget_started_before_the_calculator(&["calculator"]);

        let (owner, _) = find_prefix_match(&host.slots, "=1").expect("someone owns it");

        assert_eq!(owner.id(), "calculator");
        assert_eq!(
            host.prefixes("early")
                .into_iter()
                .map(|claim| (claim.prefix, claim.lost_to))
                .collect::<Vec<_>>(),
            [("=".to_owned(), Some("calculator".to_owned()))]
        );
    }

    #[test]
    fn an_unlisted_development_gadget_loses_a_prefix_to_the_gadget_that_started_first() {
        let host = host_where_a_user_gadget_started_before_the_calculator(&[]);

        let (owner, _) = find_prefix_match(&host.slots, "=1").expect("someone owns it");

        assert_eq!(owner.id(), "early");
    }

    /// Runs `start` of a host over `fixture` the way the app does and
    /// returns the host.
    fn started(mut fixture: Fixture) -> Arc<GadgetHost> {
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let host = Arc::new(fixture.host);
        host.start_gadgets();
        host
    }

    #[test]
    fn a_gadget_that_crashed_stays_off_when_the_host_starts_again() {
        let mut first = fixture();
        let crashed = register_crasher(&mut first);
        first.store.set("enabled.crasher", serde_json::json!(true));
        assert!(crashed.crash("wasm trap: unreachable"));

        // The next run reads the settings file the crash saved.
        let Fixture {
            _dir, host, store, ..
        } = first;
        drop((host, store));
        let mut second = fixture_in(_dir);
        let again = register_crasher(&mut second);
        let _host = started(second);

        assert_eq!(again.enables(), 0, "a gadget that is off is not started");
    }

    #[test]
    fn a_gadget_that_is_on_starts_when_the_host_starts() {
        let mut fixture = fixture();
        let probe = register_crasher(&mut fixture);
        fixture
            .store
            .set("enabled.crasher", serde_json::json!(true));
        let _host = started(fixture);

        probe
            .enabled
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the gadget did not start within 10 s");

        assert_eq!(probe.enables(), 1);
    }

    // -------------------------------------------------------
    // Capabilities built from the services
    // -------------------------------------------------------

    #[test]
    fn the_clipboard_cap_writes_through_the_services() {
        let fixture = fixture();

        let caps = GadgetHost::build_provisioned_caps(
            "notes",
            &[CapRequest::Clipboard],
            &fixture.context(),
            None,
            &Collector::new(false).log(),
        )
        .expect("caps");
        caps.clipboard
            .as_ref()
            .expect("clipboard cap")
            .write_text("copied")
            .expect("writes");

        assert_eq!(
            *fixture.services.clipboard.lock().expect("not poisoned"),
            vec!["copied"]
        );
    }

    #[test]
    fn a_clipboard_failure_carries_the_services_message() {
        let fixture = fixture();
        *fixture
            .services
            .clipboard_error
            .lock()
            .expect("not poisoned") = Some("pasteboard busy".to_string());
        let caps = GadgetHost::build_provisioned_caps(
            "notes",
            &[CapRequest::Clipboard],
            &fixture.context(),
            None,
            &Collector::new(false).log(),
        )
        .expect("caps");

        let error = caps
            .clipboard
            .as_ref()
            .expect("clipboard cap")
            .write_text("copied")
            .expect_err("the services refuse");

        assert!(error.guest_message().contains("pasteboard busy"), "{error}");
    }

    #[test]
    fn the_opener_cap_opens_through_the_services_within_its_permissions() {
        let fixture = fixture();
        let caps = GadgetHost::build_provisioned_caps(
            "links",
            &[CapRequest::Opener {
                permissions: OpenerPermissions {
                    schemes: vec!["https".to_string()],
                    open_path: false,
                    reveal_path: true,
                },
            }],
            &fixture.context(),
            None,
            &Collector::new(false).log(),
        )
        .expect("caps");
        let opener = caps.opener.as_ref().expect("opener cap");

        opener
            .open_url("https://torchsnap.app", &crate::host::OpenLimit::none())
            .expect("opens");
        opener
            .reveal_path("/tmp/file", &crate::host::OpenLimit::none())
            .expect("reveals");
        assert!(
            opener
                .open_path("/tmp/file", &crate::host::OpenLimit::none())
                .is_err()
        );
        assert!(
            opener
                .open_url("ftp://example.test", &crate::host::OpenLimit::none())
                .is_err()
        );

        assert_eq!(
            fixture.services.calls(),
            vec!["open_url https://torchsnap.app", "reveal_path /tmp/file"]
        );
    }

    #[test]
    fn the_opener_cap_refuses_a_relative_path_before_the_services_see_it() {
        let fixture = fixture();
        let caps = GadgetHost::build_provisioned_caps(
            "links",
            &[CapRequest::Opener {
                permissions: OpenerPermissions {
                    schemes: vec![],
                    open_path: true,
                    reveal_path: true,
                },
            }],
            &fixture.context(),
            None,
            &Collector::new(false).log(),
        )
        .expect("caps");
        let opener = caps.opener.as_ref().expect("opener cap");

        opener
            .open_path("rel", &crate::host::OpenLimit::none())
            .expect_err("relative");
        opener
            .reveal_path("rel", &crate::host::OpenLimit::none())
            .expect_err("relative");
        opener
            .reveal_path("/tmp/file", &crate::host::OpenLimit::none())
            .expect("absolute");

        assert_eq!(fixture.services.calls(), vec!["reveal_path /tmp/file"]);
    }

    #[test]
    fn sql_storage_opens_under_the_app_data_dir_of_the_services_and_not_before() {
        let fixture = fixture();

        let caps = GadgetHost::build_provisioned_caps(
            "notes",
            &[CapRequest::SqlStorage {
                config: crate::caps::SqlStorageConfig {
                    migrations: vec!["CREATE TABLE notes (id INTEGER PRIMARY KEY);".to_string()],
                    max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
                },
            }],
            &fixture.context(),
            None,
            &Collector::new(false).log(),
        )
        .expect("caps");

        let database = fixture
            .services
            .app_data_dir()
            .expect("dir")
            .join("gadget-home/notes/sql/storage.sqlite3");
        assert!(
            !database.exists(),
            "provisioning opened {}",
            database.display()
        );
        let cap = caps.sql_storage.as_ref().expect("sql cap");
        assert_eq!(cap.db_path(), database);
        cap.open().expect("the database opens");
        assert!(database.exists(), "{}", database.display());
    }

    /// A turn-off or a quit cuts the migrations, so a long limit holds
    /// nothing the user cannot stop, and a large database gets its rebuild.
    #[test]
    fn the_migrations_of_a_gadget_get_five_minutes() {
        assert_eq!(
            super::MIGRATION_TIME_LIMIT,
            std::time::Duration::from_secs(300)
        );
        assert_eq!(
            super::MIGRATION_TIME_LIMIT,
            crate::wasm::runtime::limits::GuestLimits::default().rebuild
        );
    }

    #[test]
    fn a_migration_that_never_ends_fails_the_open_with_the_time_limit_set_at_provisioning() {
        // On a thread of its own, so a migration that nothing stops fails
        // the test after ten seconds instead of hanging it.
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            super::MIGRATION_LIMIT
                .with(|limit| limit.set(Some(std::time::Duration::from_millis(200))));
            let fixture = fixture();
            let caps = GadgetHost::build_provisioned_caps(
                "notes",
                &[CapRequest::SqlStorage {
                    config: crate::caps::SqlStorageConfig {
                        migrations: vec![
                            "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
                             (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
                                .to_string(),
                        ],
                        max_bytes: torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES,
                    },
                }],
                &fixture.context(),
                None,
                &Collector::new(false).log(),
            )
            .expect("provisioning runs no migration");
            let result = caps
                .sql_storage
                .as_ref()
                .expect("sql cap")
                .open()
                .map(|_| ())
                .map_err(|error| format!("{error:#}"));
            crate::best_effort::discard(
                sender.send(result),
                "the test gave up waiting and dropped the receiver",
            );
        });
        let result = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the migration ran past every bound");

        let error = result.expect_err("the migration never finishes");
        assert!(error.contains("ran past the call's time limit"), "{error}");
    }

    #[test]
    fn the_settings_cap_reads_the_store_under_the_gadgets_namespace() {
        let fixture = fixture();
        fixture
            .store
            .set("gadgets.notes.fontSize", serde_json::json!(14));

        let caps = GadgetHost::build_provisioned_caps(
            "notes",
            &[CapRequest::Settings],
            &fixture.context(),
            None,
            &Collector::new(false).log(),
        )
        .expect("caps");

        assert_eq!(
            caps.settings
                .as_ref()
                .expect("settings cap")
                .get::<u32>("fontSize"),
            Some(14)
        );
    }

    // -------------------------------------------------------
    // User stamps
    // -------------------------------------------------------

    /// A gadget that writes down the stamps its calls came with and keeps
    /// the sink the host gave it.
    struct StampGadget {
        seen: Arc<Mutex<Vec<String>>>,
        sink: SinkSlot,
    }

    impl ErasedSearch for StampGadget {
        fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
            self.seen
                .lock()
                .expect("not poisoned")
                .push("unstamped execute".into());
            Ok(NativeOutcome::none())
        }

        fn execute_stamped(
            &self,
            command: &str,
            stamp: Option<crate::gadgets::UserStamp>,
        ) -> anyhow::Result<NativeOutcome> {
            self.seen
                .lock()
                .expect("not poisoned")
                .push(format!("execute {command} {:?}", stamp.map(|s| s.value)));
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for StampGadget {
        fn id(&self) -> &str {
            "stamper"
        }

        fn shortcuts(&self) -> Vec<GadgetShortcut> {
            vec![GadgetShortcut {
                id: "open".into(),
                label: "Open".into(),
                default_shortcut: "Alt+T".into(),
                settings_key: "openShortcut".into(),
            }]
        }

        fn handle_shortcut_stamped(
            &self,
            shortcut_id: &str,
            stamp: Option<crate::gadgets::UserStamp>,
        ) -> anyhow::Result<NativeOutcome> {
            self.seen.lock().expect("not poisoned").push(format!(
                "shortcut {shortcut_id} {:?}",
                stamp.map(|s| s.value)
            ));
            Ok(NativeOutcome::none())
        }

        fn set_effect_sink(&self, sink: Arc<dyn crate::gadgets::GadgetEffectSink>) {
            *self.sink.lock().expect("not poisoned") = Some(sink);
        }
    }

    /// Where a [`StampGadget`] keeps the sink the host gave it.
    type SinkSlot = Arc<Mutex<Option<Arc<dyn crate::gadgets::GadgetEffectSink>>>>;

    fn stamp_fixture() -> (Fixture, Arc<Mutex<Vec<String>>>, SinkSlot) {
        let mut fixture = fixture();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::new(Mutex::new(None));
        fixture.add_gadget(Arc::new(StampGadget {
            seen: Arc::clone(&seen),
            sink: Arc::clone(&sink),
        }));
        (fixture, seen, sink)
    }

    fn stamp_of(value: u64, age: std::time::Duration) -> crate::gadgets::UserStamp {
        crate::gadgets::UserStamp {
            value,
            user_event_at: std::time::Instant::now()
                .checked_sub(age)
                .expect("the clock has run for longer than the age"),
        }
    }

    #[test]
    fn an_action_hands_the_stamp_of_its_key_press_to_the_gadget() {
        let (fixture, seen, _sink) = stamp_fixture();
        let generation = fixture.host.entry_store.begin_search();
        let mut entry = scored_entry("e1", 1);
        entry.actions = EntryActions {
            primary: Some(Action::labeled("Do", "do-it".to_string())),
            ..EntryActions::new()
        };
        fixture
            .host
            .entry_store
            .insert(generation, "stamper", &[entry]);

        fixture
            .host
            .execute(
                "stamper",
                "e1",
                Slot::Primary,
                Some(stamp_of(7, std::time::Duration::ZERO)),
                &*fixture.services,
            )
            .expect("executes");

        assert_eq!(
            *seen.lock().expect("not poisoned"),
            ["execute do-it Some(7)"]
        );
        fixture.host.disable_all();
    }

    #[test]
    fn a_shortcut_press_asks_the_host_for_its_stamp_and_hands_it_to_the_gadget() {
        let (fixture, seen, _sink) = stamp_fixture();
        *fixture.services.stamp.lock().expect("not poisoned") =
            Some(stamp_of(9, std::time::Duration::ZERO));
        fixture.host.register_all_shortcuts(&fixture.services());

        press(&fixture.services, "gadgets.stamper.openShortcut");

        assert_eq!(
            *seen.lock().expect("not poisoned"),
            ["shortcut open Some(9)"]
        );
    }

    #[test]
    fn the_effects_of_a_background_call_reach_the_host_with_a_live_stamp() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let sink = sink
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host gave the gadget a sink");

        sink.apply(
            "stamper",
            Some(stamp_of(7, std::time::Duration::from_secs(1))),
            vec![Effect::Dismiss],
        );

        assert_eq!(
            fixture.services.calls().last().cloned(),
            Some("apply_gadget_effects stamper Some(7) [\"dismiss\"]".to_string())
        );
    }

    #[test]
    fn a_stamp_older_than_its_lifetime_reaches_the_host_as_none() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let sink = sink
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host gave the gadget a sink");

        sink.apply(
            "stamper",
            Some(stamp_of(
                7,
                crate::gadgets::UserStamp::LIFETIME + std::time::Duration::from_secs(1),
            )),
            vec![Effect::Dismiss, Effect::ShowMessage("late".into())],
        );

        assert!(
            !fixture
                .services
                .calls()
                .iter()
                .any(|call| call.starts_with("apply_gadget_effects")),
            "an expired stamp honours neither dismiss nor show-message: {:?}",
            fixture.services.calls()
        );
    }

    #[test]
    fn an_expired_stamp_still_lets_the_other_effects_through() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let sink = started_sink(&mut fixture, &sink);

        sink.apply(
            "stamper",
            Some(stamp_of(
                7,
                crate::gadgets::UserStamp::LIFETIME + std::time::Duration::from_secs(1),
            )),
            vec![
                Effect::ShowMessage("late".into()),
                Effect::OpenSettings,
                Effect::Dismiss,
            ],
        );

        assert_eq!(
            fixture.services.calls().last().cloned(),
            Some("apply_gadget_effects stamper None [\"open-settings\"]".to_string())
        );
    }

    #[test]
    fn a_message_without_any_stamp_is_dropped_like_a_dismiss() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let sink = started_sink(&mut fixture, &sink);

        sink.apply("stamper", None, vec![Effect::ShowMessage("lone".into())]);

        assert!(
            !fixture
                .services
                .calls()
                .iter()
                .any(|call| call.starts_with("apply_gadget_effects")),
            "{:?}",
            fixture.services.calls()
        );
    }

    // -------------------------------------------------------
    // Problems a gadget reports
    // -------------------------------------------------------

    /// The sink the host gave the gadget of [`stamp_fixture`], once the
    /// host started.
    fn started_sink(
        fixture: &mut Fixture,
        sink: &SinkSlot,
    ) -> Arc<dyn crate::gadgets::GadgetEffectSink> {
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        sink.lock()
            .expect("not poisoned")
            .clone()
            .expect("the host gave the gadget a sink")
    }

    #[test]
    fn a_reported_problem_is_kept_for_settings_and_announced_and_goes_no_further() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let sink = started_sink(&mut fixture, &sink);

        sink.apply(
            "stamper",
            None,
            vec![Effect::ReportProblem("token expired".into())],
        );

        assert_eq!(
            fixture.host.problems().get("stamper").map(String::as_str),
            Some("token expired")
        );
        assert_eq!(
            fixture.services.calls().last().map(String::as_str),
            Some("emit GadgetStatusChanged"),
            "settings re-read the notes, and the launcher is not asked to do anything"
        );
    }

    #[test]
    fn a_reported_problem_is_cleaned_and_cut_at_500_characters() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let sink = started_sink(&mut fixture, &sink);

        sink.apply(
            "stamper",
            None,
            vec![Effect::ReportProblem(format!(
                "x\u{202e}y{}",
                "z".repeat(600)
            ))],
        );

        let kept = fixture.host.problems().remove("stamper").expect("kept");
        assert_eq!(kept.chars().count(), 500);
        assert!(kept.starts_with("xyz"), "{kept}");
    }

    #[test]
    fn a_reported_problem_without_words_still_shows_a_text() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let sink = started_sink(&mut fixture, &sink);

        sink.apply("stamper", None, vec![Effect::ReportProblem("  \n".into())]);

        assert_eq!(
            fixture.host.problems().get("stamper").map(String::as_str),
            Some("The gadget did not say what is wrong")
        );
    }

    /// How often the host told Settings that a gadget's status changed.
    fn status_announcements(fixture: &Fixture) -> usize {
        fixture
            .services
            .calls()
            .iter()
            .filter(|call| *call == "emit GadgetStatusChanged")
            .count()
    }

    fn launcher_was_asked(fixture: &Fixture) -> bool {
        fixture
            .services
            .calls()
            .iter()
            .any(|call| call.starts_with("apply_gadget_effects"))
    }

    #[test]
    fn a_cleared_problem_is_removed_and_announced_and_goes_no_further() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let sink = started_sink(&mut fixture, &sink);
        sink.apply(
            "stamper",
            None,
            vec![Effect::ReportProblem("token expired".into())],
        );
        let announced = status_announcements(&fixture);

        sink.apply("stamper", None, vec![Effect::ClearProblem]);

        assert_eq!(fixture.host.problems().get("stamper"), None);
        assert_eq!(status_announcements(&fixture), announced + 1);
        assert!(
            !launcher_was_asked(&fixture),
            "{:?}",
            fixture.services.calls()
        );
    }

    #[test]
    fn clearing_without_a_problem_announces_nothing() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let sink = started_sink(&mut fixture, &sink);
        let announced = status_announcements(&fixture);

        sink.apply("stamper", None, vec![Effect::ClearProblem]);

        assert_eq!(status_announcements(&fixture), announced);
        assert!(
            !launcher_was_asked(&fixture),
            "{:?}",
            fixture.services.calls()
        );
    }

    #[test]
    fn a_report_and_a_clear_in_one_answer_apply_in_their_order() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let sink = started_sink(&mut fixture, &sink);

        sink.apply(
            "stamper",
            None,
            vec![Effect::ReportProblem("lost".into()), Effect::ClearProblem],
        );
        assert_eq!(fixture.host.problems().get("stamper"), None);

        sink.apply(
            "stamper",
            None,
            vec![Effect::ClearProblem, Effect::ReportProblem("lost".into())],
        );
        assert_eq!(
            fixture.host.problems().get("stamper").map(String::as_str),
            Some("lost")
        );
    }

    #[test]
    fn the_other_effects_of_a_background_call_still_reach_the_host_services() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let sink = started_sink(&mut fixture, &sink);

        sink.apply(
            "stamper",
            None,
            vec![Effect::ReportProblem("lost".into()), Effect::OpenSettings],
        );

        assert!(
            fixture
                .services
                .calls()
                .contains(&"apply_gadget_effects stamper None [\"open-settings\"]".to_string()),
            "{:?}",
            fixture.services.calls()
        );
    }

    #[test]
    fn a_crash_drops_the_problem_note_of_the_gadget() {
        let mut fixture = fixture();
        let probe = register_crasher(&mut fixture);
        fixture
            .store
            .set("enabled.crasher", serde_json::json!(true));
        fixture.host.problem_notes.record("crasher", "lost".into());

        assert!(probe.crash("wasm trap: unreachable"));

        assert!(fixture.host.problems().is_empty());
    }

    /// A host over a gadget whose action answers `outcome`, after the
    /// action ran.
    fn executed_fixture(outcome: NativeOutcome) -> Fixture {
        executed_fixture_after(outcome, |_| {})
    }

    /// [`executed_fixture`] with `prepare` run on the host before the
    /// action.
    fn executed_fixture_after(outcome: NativeOutcome, prepare: impl FnOnce(&Fixture)) -> Fixture {
        let mut fixture = fixture();
        fixture.add_gadget(Arc::new(
            MockGadget::new("gadget-a").with_execute_response(outcome),
        ));
        let generation = fixture.host.entry_store.begin_search();
        let mut entry = scored_entry("e1", 1);
        entry.actions = EntryActions {
            primary: Some(Action::labeled("Do", "do-it".to_string())),
            ..EntryActions::new()
        };
        fixture
            .host
            .entry_store
            .insert(generation, "gadget-a", &[entry]);
        prepare(&fixture);
        fixture
            .host
            .execute("gadget-a", "e1", Slot::Primary, None, &*fixture.services)
            .expect("executes");
        fixture
    }

    #[test]
    fn an_action_that_reports_a_problem_leaves_a_note() {
        let fixture = executed_fixture(outcome_of(vec![Effect::ReportProblem("lost".into())]));

        assert_eq!(
            fixture.host.problems().get("gadget-a").map(String::as_str),
            Some("lost")
        );
    }

    #[test]
    fn a_shortcut_that_reports_a_problem_leaves_a_note() {
        let (_calls, _records, fixture) =
            press_shortcut_answering_in(outcome_of(vec![Effect::ReportProblem("lost".into())]));

        assert_eq!(
            fixture.host.problems().get("things").map(String::as_str),
            Some("lost")
        );
    }

    #[test]
    fn an_action_that_clears_its_problem_removes_the_note() {
        let fixture = executed_fixture_after(outcome_of(vec![Effect::ClearProblem]), |fixture| {
            fixture.host.problem_notes.record("gadget-a", "lost".into());
        });

        assert_eq!(fixture.host.problems().get("gadget-a"), None);
    }

    #[test]
    fn a_shortcut_that_clears_its_problem_removes_the_note() {
        let (_calls, _records, fixture) =
            press_shortcut_answering_after(outcome_of(vec![Effect::ClearProblem]), |fixture| {
                fixture.host.problem_notes.record("things", "lost".into());
            });

        assert_eq!(fixture.host.problems().get("things"), None);
    }

    // -------------------------------------------------------
    // Refreshing a gadget's search results
    // -------------------------------------------------------

    /// What a [`RefreshGadget`] does at its next `search`.
    #[derive(Default)]
    struct SearchGate {
        /// Told when the search started.
        entered: Option<std::sync::mpsc::Sender<()>>,
        /// The search waits for this before it answers.
        release: Option<std::sync::mpsc::Receiver<()>>,
    }

    /// A gadget that answers every search with one entry named after how
    /// often it was asked, claims the prefix `r:`, and keeps the sink the
    /// host gave it.
    struct RefreshGadget {
        calls: std::sync::atomic::AtomicUsize,
        asked: Mutex<Vec<(String, Option<String>)>>,
        gate: Mutex<SearchGate>,
        sink: SinkSlot,
        /// How many of the next searches answer nothing, as a gadget that
        /// skipped them answers.
        silent_searches: std::sync::atomic::AtomicUsize,
    }

    impl RefreshGadget {
        fn new() -> (Arc<Self>, SinkSlot) {
            let sink: SinkSlot = Arc::default();
            let gadget = Arc::new(Self {
                calls: std::sync::atomic::AtomicUsize::new(0),
                asked: Mutex::default(),
                gate: Mutex::default(),
                sink: Arc::clone(&sink),
                silent_searches: std::sync::atomic::AtomicUsize::new(0),
            });
            (gadget, sink)
        }

        /// The next `count` searches answer nothing.
        fn answer_nothing_to(&self, count: usize) {
            self.silent_searches.store(count, Ordering::SeqCst);
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }

        /// The next `search` announces itself and waits to be released.
        fn hold_next_search(&self) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
            let (entered_tx, entered_rx) = std::sync::mpsc::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            *self.gate.lock().expect("not poisoned") = SearchGate {
                entered: Some(entered_tx),
                release: Some(release_rx),
            };
            (entered_rx, release_tx)
        }
    }

    impl ErasedSearch for RefreshGadget {
        fn search(&self, query: &str, matched_prefix: Option<&str>) -> Option<GadgetResponse> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            self.asked
                .lock()
                .expect("not poisoned")
                .push((query.to_owned(), matched_prefix.map(str::to_owned)));
            let gate = std::mem::take(&mut *self.gate.lock().expect("not poisoned"));
            if let Some(entered) = gate.entered {
                crate::best_effort::discard(entered.send(()), "the test listens");
            }
            if let Some(release) = gate.release {
                release
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .expect("the test releases the search");
            }
            let silent = self
                .silent_searches
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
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

        fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for RefreshGadget {
        fn id(&self) -> &str {
            "refresher"
        }

        fn search_prefixes(&self) -> Arc<[String]> {
            Arc::from(["r:".to_owned()])
        }

        fn set_effect_sink(&self, sink: Arc<dyn crate::gadgets::GadgetEffectSink>) {
            *self.sink.lock().expect("not poisoned") = Some(sink);
        }
    }

    /// The messages a search sends, in order.
    type Received = Arc<Mutex<Vec<SearchMessage>>>;

    fn collecting_sink() -> (Arc<dyn ResultSink>, Received, std::sync::mpsc::Receiver<()>) {
        let received: Received = Arc::default();
        let kept = Arc::clone(&received);
        let (arrived_tx, arrived_rx) = std::sync::mpsc::channel();
        let sink: Arc<dyn ResultSink> = Arc::new(
            move |message: SearchMessage| -> Result<(), crate::sinks::SinkClosed> {
                kept.lock().expect("not poisoned").push(message);
                crate::best_effort::discard(arrived_tx.send(()), "the test may stop listening");
                Ok(())
            },
        );
        (sink, received, arrived_rx)
    }

    /// The messages of a search as lines, rows and inline views alike, in
    /// the order they came.
    fn messages_of(received: &Received) -> Vec<String> {
        received
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|message| match message {
                SearchMessage::SearchResults { entries, .. } => format!(
                    "results {}",
                    entries
                        .iter()
                        .map(|e| e.inner.title.as_str())
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                SearchMessage::Refreshed { source, entries } => format!(
                    "refreshed {source} {}",
                    entries
                        .iter()
                        .map(|e| e.inner.title.as_str())
                        .collect::<Vec<_>>()
                        .join(",")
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
    fn titles(received: &Received) -> Vec<String> {
        messages_of(received)
            .into_iter()
            .filter(|line| !line.starts_with("inline") && !line.starts_with("note"))
            .collect()
    }

    /// The host of [`refreshing_host`], its gadget and the gadget's sink
    /// slot, the search's sink, what the sink received, a signal per
    /// message and the host services.
    type RefreshRig = (
        Arc<GadgetHost>,
        Arc<RefreshGadget>,
        SinkSlot,
        Arc<dyn ResultSink>,
        Received,
        std::sync::mpsc::Receiver<()>,
        Arc<RecordingHost>,
    );

    /// A started host over a [`RefreshGadget`], after a search for `query`.
    fn refreshing_host(query: &str) -> RefreshRig {
        refreshing_host_whose_gadget(query, |_| {})
    }

    /// [`refreshing_host`], with `prepare` run on the gadget before the
    /// search.
    fn refreshing_host_whose_gadget(
        query: &str,
        prepare: impl FnOnce(&RefreshGadget),
    ) -> RefreshRig {
        let mut fixture = fixture();
        let (gadget, sink_slot) = RefreshGadget::new();
        prepare(&gadget);
        fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
        let services = Arc::clone(&fixture.services);
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let host = Arc::new(fixture.host);
        host.refresh.bind(Arc::downgrade(&host));
        host.slots[0].running.store(true, Ordering::SeqCst);
        let (sink, received, arrived) = collecting_sink();
        crate::runtime::block_on(host.search(query, Arc::clone(&sink)));
        (host, gadget, sink_slot, sink, received, arrived, services)
    }

    #[test]
    fn a_views_declared_prefix_is_known_while_its_gadget_runs() {
        let mut fixture = fixture();
        let gadget =
            Arc::new(MockGadget::new("notes").with_views(&[("list", Some("v ")), ("plain", None)]));
        fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let host = &fixture.host;

        assert_eq!(host.view_prefix("notes", "list").as_deref(), Some("v "));
        assert_eq!(host.view_prefix("notes", "plain"), None);
        assert_eq!(host.view_prefix("notes", "nope"), None);
        assert_eq!(host.view_prefix("ghost", "list"), None);
    }

    #[test]
    fn a_view_opens_only_on_a_running_gadget_that_has_it() {
        let mut fixture = fixture();
        let gadget = Arc::new(MockGadget::new("notes").with_views(&[("list", Some("v "))]));
        fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let request = |view: &str| crate::views::OpenView {
            view: view.into(),
            argument: None,
            query: String::new(),
            stamp: None,
            rebuild: false,
            remembered: None,
        };
        let sink = || tokio::sync::mpsc::unbounded_channel().0;
        let host = &fixture.host;

        assert_eq!(
            host.open_view("notes", request("nope"), sink()),
            Err(crate::views::OpenRefused::NoSuchView("nope".into()))
        );
        assert_eq!(
            host.open_view("notes", request("list"), sink()),
            Err(crate::views::OpenRefused::Closed),
            "the mock runs no sessions"
        );
        assert_eq!(
            host.open_view("ghost", request("list"), sink()),
            Err(crate::views::OpenRefused::Closed)
        );
        let session = crate::views::SessionId(1);
        assert_eq!(
            host.send_view(
                "notes",
                session,
                crate::views::UiEvent::Query("x".into()),
                None
            ),
            None
        );
        assert!(!host.activate_view("notes", session, 1, "/x", Slot::Primary, stamp_now()));
        host.report_view_painted("notes", session, 1);
        assert_eq!(
            host.open_view_link("notes", session, 1, "/x#link0", stamp_now()),
            Err(crate::views::LinkRefused::NotOpen)
        );
        host.want_view_window(
            "notes",
            session,
            crate::views::CollectionWindow {
                start: 0,
                count: 50,
                selected: None,
                visible: 0..8,
            },
        );
        host.close_view("notes", session);
    }

    fn stamp_now() -> UserStamp {
        UserStamp {
            value: 1,
            user_event_at: std::time::Instant::now(),
        }
    }

    // -------------------------------------------------------
    // The views and settings page of a native gadget, driven
    // through the host
    // -------------------------------------------------------

    /// A native view that is one markdown link, and reports a problem as
    /// it opens.
    struct DocsView;

    impl torchsnap_gadget_ui::View for DocsView {
        const NAME: &'static str = "docs";
        type Context = ();
        type Msg = ();

        fn open(
            _context: &(),
            _request: torchsnap_gadget_ui::OpenRequest,
        ) -> Result<(Self, torchsnap_gadget_ui::Cmd<()>), String> {
            Ok((
                DocsView,
                torchsnap_gadget_ui::Cmd::report_problem("the docs are stale"),
            ))
        }

        fn update(
            &mut self,
            _context: &(),
            _event: torchsnap_gadget_ui::Event<()>,
        ) -> torchsnap_gadget_ui::Cmd<()> {
            torchsnap_gadget_ui::Cmd::none()
        }

        fn view(&self) -> torchsnap_gadget_ui::ui::Node<()> {
            torchsnap_gadget_ui::ui::markdown("[docs](https://example.com/docs)")
                .key("md")
                .into()
        }
    }

    /// A native view of one item, whose activation the host does not
    /// record as a use.
    struct PlainListView;

    impl torchsnap_gadget_ui::View for PlainListView {
        const NAME: &'static str = "plain";
        type Context = ();
        type Msg = ();

        fn open(
            _context: &(),
            _request: torchsnap_gadget_ui::OpenRequest,
        ) -> Result<(Self, torchsnap_gadget_ui::Cmd<()>), String> {
            Ok((PlainListView, torchsnap_gadget_ui::Cmd::none()))
        }

        fn update(
            &mut self,
            _context: &(),
            _event: torchsnap_gadget_ui::Event<()>,
        ) -> torchsnap_gadget_ui::Cmd<()> {
            torchsnap_gadget_ui::Cmd::none()
        }

        fn view(&self) -> torchsnap_gadget_ui::ui::Node<()> {
            torchsnap_gadget_ui::ui::list("Items")
                .items(
                    &["one"],
                    |item| *item,
                    |item| torchsnap_gadget_ui::ui::item(*item, *item).primary("Run", ()),
                )
                .into()
        }
    }

    /// A native gadget that runs `ui` as its views and answers one
    /// statistics item (`totals`) and one action item (`clear`) of its
    /// settings page. The action reports a failure.
    struct NativeGadget {
        id: &'static str,
        ui: Option<Arc<dyn crate::views::ErasedUi>>,
    }

    impl ErasedSearch for NativeGadget {
        fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for NativeGadget {
        fn id(&self) -> &str {
            self.id
        }

        fn ui(&self) -> Option<Arc<dyn crate::views::ErasedUi>> {
            self.ui.clone()
        }

        fn stats(&self, item: &str) -> anyhow::Result<Vec<crate::gadgets::StatLine>> {
            anyhow::ensure!(item == "totals", "no statistics \"{item}\"");
            Ok(vec![crate::gadgets::StatLine {
                label: "Entries".into(),
                value: "3".into(),
            }])
        }

        fn settings_action(
            &self,
            item: &str,
        ) -> anyhow::Result<crate::gadgets::SettingsActionReply> {
            anyhow::ensure!(item == "clear", "no action \"{item}\"");
            Ok(crate::gadgets::SettingsActionReply {
                message: Some("the cache is locked".into()),
            })
        }
    }

    /// A host over native gadgets, each started, as `(id, views)`.
    fn native_fixture(
        gadgets: Vec<(&'static str, Option<Arc<dyn crate::views::ErasedUi>>)>,
    ) -> Fixture {
        let mut fixture = fixture();
        for (id, ui) in gadgets {
            fixture.add_gadget(Arc::new(NativeGadget { id, ui }));
        }
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        for slot in &fixture.host.slots {
            slot.start();
        }
        fixture
    }

    fn notes_fixture(notes: &Arc<crate::views::native::tests::Notes>) -> Fixture {
        let views = crate::views::ViewHost::<crate::views::native::tests::NotesView>::new(
            Arc::clone(notes),
        );
        native_fixture(vec![("notes", Some(Arc::new(views)))])
    }

    type ViewMessages = tokio::sync::mpsc::UnboundedReceiver<crate::views::ViewMessage>;

    /// The next message of a session, waited for at most ten seconds.
    fn next_view_message(messages: &mut ViewMessages) -> crate::views::ViewMessage {
        crate::runtime::block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(10), messages.recv())
                .await
                .expect("a message comes")
                .expect("the lane keeps the channel open")
        })
    }

    /// The next message, which must be an update: its tree version and the
    /// tree when it changed.
    fn next_update(
        messages: &mut ViewMessages,
    ) -> (
        u64,
        Option<Arc<torchsnap_gadget_ui::model::ValidView<crate::commands::types::EntryIcon>>>,
    ) {
        match next_view_message(messages) {
            crate::views::ViewMessage::Update { version, tree, .. } => (version, tree),
            other => panic!("an update, got {other:?}"),
        }
    }

    /// Where the item `key` of the first tree of a list stands.
    fn item_path(
        tree: &torchsnap_gadget_ui::model::ValidView<crate::commands::types::EntryIcon>,
        key: &str,
    ) -> String {
        tree.collection()
            .expect("a list")
            .items()
            .iter()
            .filter_map(|slot| slot.item())
            .find(|item| item.key() == key)
            .unwrap_or_else(|| panic!("the list holds {key}"))
            .path()
            .to_owned()
    }

    fn open_notes(
        host: &GadgetHost,
    ) -> (
        crate::views::SessionId,
        ViewMessages,
        u64,
        Arc<torchsnap_gadget_ui::model::ValidView<crate::commands::types::EntryIcon>>,
    ) {
        let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
        let session = host
            .open_view(
                "notes",
                crate::views::native::tests::request("notes", ""),
                sink,
            )
            .expect("the running gadget opens its view");
        let (version, tree) = next_update(&mut messages);
        (session, messages, version, tree.expect("the first tree"))
    }

    #[test]
    fn a_native_view_opens_through_the_host_and_shows_its_first_tree() {
        let notes = crate::views::native::tests::Notes::with(&["milk", "bread"]);
        let fixture = notes_fixture(&notes);

        let (_session, _messages, version, tree) = open_notes(&fixture.host);

        assert_eq!(version, 1);
        let keys: Vec<&str> = tree
            .collection()
            .expect("a list")
            .items()
            .iter()
            .filter_map(|slot| slot.item())
            .map(|item| item.key())
            .collect();
        assert_eq!(keys, ["milk", "bread"]);
        assert!(notes.take_log().iter().any(|line| line == "open:"));
    }

    #[test]
    fn activating_a_view_item_runs_its_action_and_records_its_use() {
        let notes = crate::views::native::tests::Notes::with(&["milk"]);
        let fixture = notes_fixture(&notes);
        let host = &fixture.host;
        let (session, mut messages, version, tree) = open_notes(host);
        let milk = item_path(&tree, "milk");

        assert!(host.activate_view("notes", session, version, &milk, Slot::Primary, stamp_now()));

        next_update(&mut messages);
        assert!(
            notes
                .take_log()
                .iter()
                .any(|line| line.contains("Add(\"milk\")")),
            "the view heard its action"
        );
        // The write goes to the blocking pool, so it lands after the call.
        super::tests::setting_dispatch::wait_until("the frecency write of the item", || {
            host.frecency.score("notes", "view:notes:milk") > 0
        });
    }

    #[test]
    fn activating_an_item_of_a_view_that_does_not_ask_for_it_records_no_use() {
        let notes = crate::views::native::tests::Notes::with(&["milk"]);
        let views = crate::views::ViewHost::<crate::views::native::tests::NotesView>::new(
            Arc::clone(&notes),
        );
        let plain = crate::views::ViewHost::<PlainListView>::new(Arc::new(()));
        let fixture = native_fixture(vec![
            ("lists", Some(Arc::new(plain))),
            ("notes", Some(Arc::new(views))),
        ]);
        let host = &fixture.host;
        let open = |gadget: &str, view: &str| {
            let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
            let session = host
                .open_view(gadget, crate::views::native::tests::request(view, ""), sink)
                .expect("opens");
            let (version, tree) = next_update(&mut messages);
            (session, version, tree.expect("a tree"), messages)
        };
        let (plain_session, plain_version, plain_tree, _plain_messages) = open("lists", "plain");
        let (notes_session, notes_version, notes_tree, _notes_messages) = open("notes", "notes");

        assert!(host.activate_view(
            "lists",
            plain_session,
            plain_version,
            &item_path(&plain_tree, "one"),
            Slot::Primary,
            stamp_now()
        ));
        assert!(host.activate_view(
            "notes",
            notes_session,
            notes_version,
            &item_path(&notes_tree, "milk"),
            Slot::Primary,
            stamp_now()
        ));

        // Both writes go to the blocking pool; once the one that is due has
        // landed, the one that is not due had its chance to as well.
        super::tests::setting_dispatch::wait_until("the frecency write of the item", || {
            host.frecency.score("notes", "view:notes:milk") > 0
        });
        assert_eq!(host.frecency.score("lists", "view:plain:one"), 0);
    }

    #[test]
    fn an_activation_the_session_cannot_take_is_dropped() {
        let notes = crate::views::native::tests::Notes::with(&["milk"]);
        let fixture = notes_fixture(&notes);
        let host = &fixture.host;
        let (session, _messages, version, tree) = open_notes(host);
        let milk = item_path(&tree, "milk");

        for (version, path, slot) in [
            (version + 1, milk.as_str(), Slot::Primary),
            (version, "/nowhere", Slot::Primary),
            (version, milk.as_str(), Slot::Delete),
        ] {
            assert!(
                !host.activate_view("notes", session, version, path, slot, stamp_now()),
                "{version} {path} {slot:?}"
            );
        }
    }

    #[test]
    fn a_tree_the_launcher_painted_drops_the_actions_of_the_older_ones() {
        let notes = crate::views::native::tests::Notes::with(&["milk"]);
        let fixture = notes_fixture(&notes);
        let host = &fixture.host;
        let (session, mut messages, first, tree) = open_notes(host);
        let milk = item_path(&tree, "milk");
        assert!(
            host.send_view(
                "notes",
                session,
                crate::views::UiEvent::Query("zz".into()),
                None
            )
            .is_some()
        );
        let (second, _) = next_update(&mut messages);
        assert!(second > first);
        assert!(
            host.activate_view("notes", session, first, &milk, Slot::Primary, stamp_now()),
            "the first tree is held until a later one is painted"
        );

        host.report_view_painted("notes", session, second);

        assert!(!host.activate_view("notes", session, first, &milk, Slot::Primary, stamp_now()));
    }

    #[test]
    fn the_window_the_launcher_shows_makes_the_view_call_again() {
        let notes = crate::views::native::tests::Notes::with(&["milk"]);
        let fixture = notes_fixture(&notes);
        let host = &fixture.host;
        let (session, mut messages, _version, _tree) = open_notes(host);

        host.want_view_window(
            "notes",
            session,
            crate::views::CollectionWindow {
                start: 0,
                count: 50,
                selected: None,
                visible: 0..8,
            },
        );

        next_update(&mut messages);
    }

    #[test]
    fn closing_a_view_ends_its_session() {
        let notes = crate::views::native::tests::Notes::with(&["milk"]);
        let fixture = notes_fixture(&notes);
        let host = &fixture.host;
        let (session, _messages, _version, _tree) = open_notes(host);
        let query = || crate::views::UiEvent::Query("m".into());
        assert!(host.send_view("notes", session, query(), None).is_some());

        host.close_view("notes", session);

        assert_eq!(host.send_view("notes", session, query(), None), None);
    }

    #[test]
    fn a_native_view_reports_through_the_sink_and_opens_its_links_through_the_services() {
        let docs = Arc::new(crate::views::ViewHost::<DocsView>::new(Arc::new(())));
        let fixture = native_fixture(vec![("docs", Some(docs))]);
        let host = &fixture.host;
        let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
        let session = host
            .open_view(
                "docs",
                crate::views::native::tests::request("docs", ""),
                sink,
            )
            .expect("opens");
        let (version, _) = next_update(&mut messages);
        // The lane honours the effects of a call before it takes the next
        // one, so the answer to a second call says the first is done.
        assert!(
            host.send_view(
                "docs",
                session,
                crate::views::UiEvent::Query("q".into()),
                None
            )
            .is_some()
        );
        next_update(&mut messages);

        assert_eq!(
            host.problems().get("docs").map(String::as_str),
            Some("the docs are stale"),
            "the effects of the view reach the host's sink"
        );
        let opened = host
            .open_view_link("docs", session, version, "/md#link0", stamp_now())
            .expect("the https link opens");
        assert_eq!(opened.host(), "example.com");
        assert!(
            fixture.services.wait_for_call(
                "open_url https://example.com/docs",
                std::time::Duration::from_secs(10)
            ),
            "{:?}",
            fixture.services.calls()
        );
        assert_eq!(
            host.open_view_link("docs", session, version, "/md#link1", stamp_now()),
            Err(crate::views::LinkRefused::NoSuchLink)
        );
    }

    #[test]
    fn the_stats_and_actions_of_a_settings_page_go_to_the_gadget_that_owns_them() {
        let fixture = native_fixture(vec![("pager", None)]);
        let host = &fixture.host;

        let lines = host.stats("pager", "totals").expect("the gadget answers");
        assert_eq!(
            lines,
            [crate::gadgets::StatLine {
                label: "Entries".into(),
                value: "3".into()
            }]
        );
        let error = host.stats("pager", "other").expect_err("no such item");
        assert_eq!(format!("{error:#}"), "no statistics \"other\"");

        let reply = host.settings_action("pager", "clear").expect("answers");
        assert_eq!(reply.message.as_deref(), Some("the cache is locked"));
        let error = host
            .settings_action("pager", "other")
            .expect_err("no such item");
        assert_eq!(format!("{error:#}"), "no action \"other\"");
    }

    #[test]
    fn the_stats_and_actions_of_a_gadget_that_is_unknown_or_off_are_refused() {
        let fixture = native_fixture(vec![("pager", None)]);
        let host = &fixture.host;

        let unknown = host.stats("ghost", "totals").expect_err("unknown");
        assert_eq!(unknown.to_string(), "unknown gadget source: ghost");
        let unknown = host.settings_action("ghost", "clear").expect_err("unknown");
        assert_eq!(unknown.to_string(), "unknown gadget source: ghost");

        host.slots[0].enabled.store(false, Ordering::SeqCst);
        let off = host.stats("pager", "totals").expect_err("off");
        assert_eq!(off.to_string(), "gadget `pager` is disabled");
        let off = host.settings_action("pager", "clear").expect_err("off");
        assert_eq!(off.to_string(), "gadget `pager` is disabled");
    }

    #[test]
    fn an_effect_dropped_for_want_of_a_stamp_is_named_in_the_console() {
        let (mut fixture, _seen, sink) = stamp_fixture();
        let collector = Collector::new(true);
        fixture.host.set_console(collector.log());
        let sink = started_sink(&mut fixture, &sink);

        sink.apply(
            "stamper",
            None,
            vec![Effect::Dismiss, Effect::ShowMessage("lone".into())],
        );

        let dropped: Vec<String> = collector
            .records()
            .iter()
            .filter(|record| record.target == "gadget.effect")
            .map(|record| record.message.clone())
            .collect();
        assert_eq!(dropped.len(), 2, "{dropped:?}");
        assert!(dropped[0].contains("the dismiss effect"), "{dropped:?}");
        assert!(
            dropped[1].contains("the show-message effect"),
            "{dropped:?}"
        );
    }

    #[test]
    fn an_inline_answer_for_a_search_that_is_over_still_reports_a_closed_sink() {
        let fixture = fixture();
        let generation = fixture.host.entry_store.begin_search();
        let closed: Arc<dyn ResultSink> = Arc::new(
            |_message: SearchMessage| -> Result<(), crate::sinks::SinkClosed> {
                Err(crate::sinks::SinkClosed)
            },
        );
        let open: Arc<dyn ResultSink> =
            Arc::new(|_message: SearchMessage| -> Result<(), crate::sinks::SinkClosed> { Ok(()) });
        let refused = |reason: &str| InlineAnswer::Refused(reason.into());

        assert!(
            fixture
                .host
                .update_inline(generation, "a", refused("too wide"), false, &*closed),
            "the note for the refusal met the closed sink"
        );
        assert!(
            !fixture
                .host
                .update_inline(generation, "b", refused("too wide"), false, &*open),
            "an open sink stays open"
        );
    }

    #[test]
    fn an_action_in_an_empty_slot_writes_one_error_naming_the_slot() {
        let records = records_of_executing("e1", Slot::Secondary);

        assert_eq!(records.len(), 1, "{records:#?}");
        assert_eq!(records[0].level, crate::console::Level::Error);
        assert_eq!(records[0].gadget.as_deref(), Some("gadget-a"));
        assert_eq!(records[0].target, "gadget.execute");
        assert!(
            records[0].message.contains("no action in slot Secondary"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn a_view_item_records_frecency_under_its_view_only_when_the_view_asks() {
        let activated = |item_key: Option<&str>| crate::views::Activated {
            view: "calc".into(),
            item_key: item_key.map(str::to_owned),
            seq: 1,
        };
        assert_eq!(
            view_frecency_key(&activated(Some("h1")), Slot::Primary, true),
            Some("view:calc:h1".to_owned())
        );
        assert_eq!(
            view_frecency_key(&activated(Some("h1")), Slot::Copy, true).as_deref(),
            Some("view:calc:h1")
        );
        assert_eq!(
            view_frecency_key(&activated(Some("h1")), Slot::Primary, false),
            None
        );
        assert_eq!(
            view_frecency_key(&activated(Some("h1")), Slot::OpenSettings, true),
            None
        );
        assert_eq!(
            view_frecency_key(&activated(None), Slot::Primary, true),
            None,
            "an inline"
        );
    }

    #[test]
    fn a_query_routed_to_a_view_calls_no_search() {
        let mut fixture = fixture();
        let gadget = Arc::new(
            MockGadget::new("notes")
                .with_prefixes(&["vs "])
                .with_views(&[("list", Some("v "))])
                .with_search_response(GadgetResponse::Results(vec![scored_entry("row", 100)])),
        );
        fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        fixture.host.slots[0].running.store(true, Ordering::SeqCst);

        assert_eq!(
            fixture.host.route("v milk"),
            Route::View {
                gadget: "notes".into(),
                view: "list".into(),
                prefix: "v ".into(),
            }
        );
        let (sink, received, _arrived) = collecting_sink();
        crate::runtime::block_on(fixture.host.search("v milk", Arc::clone(&sink)));
        assert_eq!(gadget.searches(), 0);
        assert_eq!(titles(&received), ["done"]);

        let (sink, received, _arrived) = collecting_sink();
        crate::runtime::block_on(fixture.host.search("vs milk", sink));
        assert_eq!(gadget.searches(), 1);
        assert_eq!(titles(&received), ["results row", "done"]);
    }

    #[test]
    fn a_refresh_answers_the_prefix_search_again_and_sends_the_new_entries() {
        let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
        assert_eq!(titles(&received), ["results answer 1", "done"]);

        crate::runtime::block_on(host.refresh_run("refresher"));

        assert_eq!(
            titles(&received).last().map(String::as_str),
            Some("refreshed refresher answer 2")
        );
        assert_eq!(
            gadget.asked.lock().expect("not poisoned").last(),
            Some(&("weather".to_owned(), Some("r:".to_owned()))),
            "it asks what the keystroke asked"
        );
    }

    #[test]
    fn a_refresh_after_a_fan_out_search_asks_the_whole_query_without_a_prefix() {
        let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("weather");

        crate::runtime::block_on(host.refresh_run("refresher"));

        assert!(
            titles(&received)
                .iter()
                .any(|line| line == "refreshed refresher answer 2"),
            "{:?}",
            titles(&received)
        );
        assert_eq!(
            gadget.asked.lock().expect("not poisoned").last(),
            Some(&("weather".to_owned(), None))
        );
    }

    /// A gadget that skipped the keystroke's search (it was busy) answers
    /// nothing; the refresh it asks for once its call ended still runs.
    #[test]
    fn a_gadget_that_answered_nothing_is_searched_again_on_its_refresh() {
        let (host, _gadget, _, _sink, received, _arrived, _services) =
            refreshing_host_whose_gadget("weather", |gadget| gadget.answer_nothing_to(1));
        let before = titles(&received);
        assert!(
            !before.iter().any(|line| line.contains("answer")),
            "{before:?}"
        );

        crate::runtime::block_on(host.refresh_run("refresher"));

        assert_eq!(
            titles(&received).last().map(String::as_str),
            Some("refreshed refresher answer 2")
        );
    }

    #[test]
    fn a_refresh_that_answers_nothing_again_sends_nothing() {
        let (host, _gadget, _, _sink, received, _arrived, _services) =
            refreshing_host_whose_gadget("weather", |gadget| gadget.answer_nothing_to(2));
        let before = titles(&received);

        crate::runtime::block_on(host.refresh_run("refresher"));

        assert_eq!(titles(&received), before, "no batch, so nothing is evicted");
    }

    #[test]
    fn a_refresh_of_a_gadget_the_search_did_not_ask_is_dropped() {
        let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");

        crate::runtime::block_on(host.refresh_run("somebody-else"));

        assert_eq!(gadget.calls(), 1);
        assert_eq!(titles(&received), ["results answer 1", "done"]);
    }

    #[test]
    fn a_refresh_after_a_newer_search_began_is_dropped() {
        let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
        host.entry_store.begin_search();

        crate::runtime::block_on(host.refresh_run("refresher"));

        assert_eq!(gadget.calls(), 1, "the gadget is not even asked");
        assert_eq!(titles(&received), ["results answer 1", "done"]);
    }

    #[test]
    fn a_refresh_whose_search_moved_on_while_the_gadget_answered_is_dropped() {
        let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
        let (entered, release) = gadget.hold_next_search();
        let refreshing = {
            let host = Arc::clone(&host);
            std::thread::spawn(move || crate::runtime::block_on(host.refresh_run("refresher")))
        };
        entered
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the refresh asks the gadget");

        host.entry_store.begin_search();
        release.send(()).expect("the search waits");
        refreshing.join().expect("the refresh ends");

        assert_eq!(titles(&received), ["results answer 1", "done"]);
    }

    #[test]
    fn a_refresh_for_a_gadget_that_is_off_is_dropped() {
        let (host, gadget, _, _sink, received, _arrived, _services) = refreshing_host("r:weather");
        host.slots[0].enabled.store(false, Ordering::SeqCst);

        crate::runtime::block_on(host.refresh_run("refresher"));

        assert_eq!(gadget.calls(), 1);
        assert_eq!(titles(&received), ["results answer 1", "done"]);
    }

    #[test]
    fn a_refresh_after_the_search_ended_is_dropped() {
        let (host, gadget, _, sink, received, _arrived, _services) = refreshing_host("r:weather");

        host.end_search(&sink);
        crate::runtime::block_on(host.refresh_run("refresher"));

        assert_eq!(gadget.calls(), 1);
        assert_eq!(titles(&received), ["results answer 1", "done"]);
    }

    // ---- what a search answer without rows means ----------

    fn entry_of(id: &str) -> ScoredEntry {
        ScoredEntry {
            id: id.to_owned(),
            title: id.to_owned(),
            subtitle: None,
            icon: None,
            score: 1,
            title_positions: crate::unicode::Utf16Positions::empty(),
            subtitle_positions: crate::unicode::Utf16Positions::empty(),
            actions: EntryActions::new().primary("Open", id.to_owned()),
        }
    }

    /// The messages a search sends to the launcher when the one gadget
    /// answers `response`.
    fn messages_for_answer(response: GadgetResponse) -> Vec<String> {
        let mut fixture = fixture();
        fixture.add_gadget(
            Arc::new(MockGadget::new("answerer").with_search_response(response)) as Arc<dyn Gadget>,
        );
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let host = Arc::new(fixture.host);
        host.refresh.bind(Arc::downgrade(&host));
        host.slots[0].running.store(true, Ordering::SeqCst);
        let (sink, received, _arrived) = collecting_sink();
        crate::runtime::block_on(host.search("anything", sink));
        titles(&received)
    }

    #[test]
    fn a_gadget_with_no_rows_tree_sends_no_batch() {
        let messages = messages_for_answer(GadgetResponse::WithInline {
            inline: InlineAnswer::None,
            results: None,
        });
        assert_eq!(messages, ["results ", "done"], "the catalog batch and done");
    }

    #[test]
    fn a_gadget_with_an_empty_rows_tree_sends_the_batch_that_evicts() {
        let messages = messages_for_answer(GadgetResponse::Results(vec![]));
        assert_eq!(messages, ["results ", "results ", "done"]);
    }

    #[test]
    fn a_gadget_with_rows_next_to_an_inline_answer_sends_its_rows() {
        let messages = messages_for_answer(GadgetResponse::WithInline {
            inline: InlineAnswer::None,
            results: Some(vec![entry_of("a")]),
        });
        assert_eq!(messages, ["results ", "results a", "done"]);
    }

    // ---- inline views ---------------------------------------

    fn inline_offer(owner: &str, key: &str, score: u32) -> InlineOffer {
        InlineOffer {
            owner: owner.to_owned(),
            key: key.to_owned(),
            title: format!("{owner} says"),
            score,
            actions: EntryActions::new().primary("Run", format!("{owner}-run")),
            content: torchsnap_gadget_ui::model::Content::from(torchsnap_gadget_ui::ui::divider())
                .validate()
                .expect("a divider is valid")
                .value
                .map_icons(&mut |_| None),
            markdown: Default::default(),
            images: Default::default(),
        }
    }

    fn offering(owner: &str, key: &str, score: u32) -> GadgetResponse {
        GadgetResponse::WithInline {
            inline: InlineAnswer::Offer(Box::new(inline_offer(owner, key, score))),
            results: None,
        }
    }

    fn taking_back() -> GadgetResponse {
        GadgetResponse::WithInline {
            inline: InlineAnswer::None,
            results: None,
        }
    }

    /// A gadget that answers with the next of its scripted answers and
    /// repeats the last one, and writes down every command it runs. It
    /// keeps the crash hook the host gives it, and its next search can be
    /// held.
    struct ScriptedGadget {
        id: String,
        prefixes: Vec<String>,
        answers: Mutex<Vec<GadgetResponse>>,
        ran: Arc<Mutex<Vec<String>>>,
        hook: Mutex<Option<crate::gadgets::CrashHook>>,
        gate: Mutex<SearchGate>,
    }

    impl ScriptedGadget {
        fn new(id: &str, answers: Vec<GadgetResponse>) -> Arc<Self> {
            Arc::new(Self {
                id: id.to_owned(),
                prefixes: Vec::new(),
                answers: Mutex::new(answers),
                ran: Arc::default(),
                hook: Mutex::default(),
                gate: Mutex::default(),
            })
        }

        fn with_prefix(id: &str, prefix: &str, answers: Vec<GadgetResponse>) -> Arc<Self> {
            Arc::new(Self {
                id: id.to_owned(),
                prefixes: vec![prefix.to_owned()],
                answers: Mutex::new(answers),
                ran: Arc::default(),
                hook: Mutex::default(),
                gate: Mutex::default(),
            })
        }

        fn ran(&self) -> Vec<String> {
            self.ran.lock().expect("not poisoned").clone()
        }

        /// Call the hook the host installed, as a crashed gadget does.
        fn crash(&self) -> bool {
            let hook = self
                .hook
                .lock()
                .expect("not poisoned")
                .clone()
                .expect("the host installed a crash hook");
            hook("wasm trap: unreachable".to_owned())
        }

        /// The next `search` announces itself and waits to be released.
        fn hold_next_search(&self) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
            let (entered_tx, entered_rx) = std::sync::mpsc::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            *self.gate.lock().expect("not poisoned") = SearchGate {
                entered: Some(entered_tx),
                release: Some(release_rx),
            };
            (entered_rx, release_tx)
        }
    }

    impl Gadget for ScriptedGadget {
        fn id(&self) -> &str {
            &self.id
        }

        fn search_prefixes(&self) -> Arc<[String]> {
            Arc::from(self.prefixes.as_slice())
        }

        fn set_crash_hook(&self, hook: crate::gadgets::CrashHook) {
            *self.hook.lock().expect("not poisoned") = Some(hook);
        }

        fn may_offer_inline(&self) -> bool {
            true
        }
    }

    impl ErasedSearch for ScriptedGadget {
        fn search(&self, _query: &str, _prefix: Option<&str>) -> Option<GadgetResponse> {
            let gate = std::mem::take(&mut *self.gate.lock().expect("not poisoned"));
            if let Some(entered) = gate.entered {
                crate::best_effort::discard(entered.send(()), "the test listens");
            }
            if let Some(release) = gate.release {
                release
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .expect("the test releases the search");
            }
            let mut answers = self.answers.lock().expect("not poisoned");
            if answers.len() > 1 {
                Some(answers.remove(0))
            } else {
                answers.first().cloned()
            }
        }

        fn execute(&self, command: &str) -> anyhow::Result<NativeOutcome> {
            self.execute_stamped(command, None)
        }

        fn execute_stamped(
            &self,
            command: &str,
            _stamp: Option<crate::gadgets::UserStamp>,
        ) -> anyhow::Result<NativeOutcome> {
            self.ran
                .lock()
                .expect("not poisoned")
                .push(command.to_owned());
            Ok(NativeOutcome::none())
        }
    }

    /// A started host over `gadgets` (each with the kind it was loaded
    /// from), and the notes clock a test moves.
    fn inline_host(
        gadgets: Vec<(Arc<ScriptedGadget>, GadgetSourceKind)>,
    ) -> (
        Arc<GadgetHost>,
        Arc<crate::wasm::runtime::clock::FakeClock>,
        Arc<RecordingHost>,
    ) {
        let mut fixture = fixture();
        for (gadget, kind) in gadgets {
            fixture.add_gadget_of_kind(gadget, kind);
        }
        let services = Arc::clone(&fixture.services);
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let clock = crate::wasm::runtime::clock::FakeClock::new();
        fixture
            .host
            .set_notes_clock(Arc::clone(&clock) as Arc<dyn crate::wasm::runtime::clock::Clock>);
        let host = Arc::new(fixture.host);
        host.refresh.bind(Arc::downgrade(&host));
        for slot in &host.slots {
            slot.running.store(true, Ordering::SeqCst);
        }
        (host, clock, services)
    }

    fn search_messages(host: &Arc<GadgetHost>, query: &str) -> (Received, Vec<String>) {
        let (sink, received, _arrived) = collecting_sink();
        crate::runtime::block_on(host.search(query, sink));
        let lines = messages_of(&received);
        (received, lines)
    }

    fn only(lines: &[String], start: &str) -> Vec<String> {
        lines
            .iter()
            .filter(|line| line.starts_with(start))
            .cloned()
            .collect()
    }

    #[test]
    fn the_best_inline_of_all_gadgets_is_the_last_one_sent() {
        let (host, _, _) = inline_host(vec![
            (
                ScriptedGadget::new("a", vec![offering("a", "k", 400)]),
                GadgetSourceKind::User,
            ),
            (
                ScriptedGadget::new("b", vec![offering("b", "k", 900)]),
                GadgetSourceKind::User,
            ),
        ]);
        let (_, lines) = search_messages(&host, "anything");
        let inlines = only(&lines, "inline");
        assert_eq!(
            inlines.last().map(String::as_str),
            Some("inline b/k"),
            "{lines:?}"
        );
        assert!(!inlines.contains(&"inline none".to_owned()), "{lines:?}");
        assert_eq!(lines.last().map(String::as_str), Some("done"));
    }

    // ---- the order of a gadget's search calls ---------------

    /// A gadget that claims `o:` and writes down the order of every search
    /// call it gets.
    struct OrderRecorder {
        orders: Mutex<Vec<crate::entry_store::SearchOrder>>,
    }

    impl ErasedSearch for OrderRecorder {
        fn search_ordered(
            &self,
            _query: &str,
            _matched_prefix: Option<&str>,
            order: crate::entry_store::SearchOrder,
        ) -> Option<GadgetResponse> {
            self.orders.lock().expect("not poisoned").push(order);
            Some(GadgetResponse::Results(Vec::new()))
        }

        fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for OrderRecorder {
        fn id(&self) -> &str {
            "recorder"
        }

        fn search_prefixes(&self) -> Arc<[String]> {
            Arc::from(["o:".to_owned()])
        }
    }

    /// A gadget that skips a call a newer one overtook needs the order of
    /// every call. A plain `search` call carries none and would never be
    /// skipped, nor skip the stale call it overtakes.
    #[test]
    fn the_host_calls_a_gadgets_search_only_with_an_order() {
        let source = include_str!("gadget_host.rs");
        let host_code = source
            .split("\n#[cfg(test)]\npub(super) mod tests {")
            .next()
            .expect("split yields a first part");
        assert!(
            !host_code.contains(".search("),
            "the host calls `search` without an order; call `search_ordered`"
        );
    }

    #[test]
    fn every_search_call_of_the_host_comes_later_in_its_order_than_the_one_before() {
        use crate::entry_store::SearchOrder;
        let recorder = Arc::new(OrderRecorder {
            orders: Mutex::default(),
        });
        let mut fixture = fixture();
        fixture.add_gadget(Arc::clone(&recorder) as Arc<dyn Gadget>);
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let host = Arc::new(fixture.host);
        host.refresh.bind(Arc::downgrade(&host));
        host.slots[0].running.store(true, Ordering::SeqCst);

        let _ = search_messages(&host, "plain");
        crate::runtime::block_on(host.refresh_run("recorder"));
        let _ = search_messages(&host, "o:prefixed");
        crate::runtime::block_on(host.refresh_run("recorder"));

        let keys: Vec<_> = recorder
            .orders
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|order| match order {
                SearchOrder::Host {
                    generation,
                    sequence,
                } => (*generation, *sequence),
                SearchOrder::Latest => panic!("the host gave a call no order"),
            })
            .collect();
        assert_eq!(keys.len(), 4, "{keys:?}");
        assert!(keys.windows(2).all(|pair| pair[0] < pair[1]), "{keys:?}");
        assert_eq!(keys[0].0, keys[1].0, "a refresh belongs to its search");
        assert_eq!(keys[2].0, keys[3].0, "a refresh belongs to its search");
    }

    // ---- when the definitive "no inline" goes out ------------

    /// The lines of a fan-out search over `quick` and a [`RefreshGadget`]
    /// that holds its answer, read once `inline none` arrived (or the
    /// wait for it ran out) and before the held gadget answers.
    fn lines_while_a_slow_gadget_answers(quick: MockGadget) -> Vec<String> {
        let mut fixture = fixture();
        fixture.add_gadget(Arc::new(quick));
        let (slow, _sink_slot) = RefreshGadget::new();
        fixture.add_gadget(Arc::clone(&slow) as Arc<dyn Gadget>);
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let host = Arc::new(fixture.host);
        host.refresh.bind(Arc::downgrade(&host));
        for slot in &host.slots {
            slot.running.store(true, Ordering::SeqCst);
        }
        let (entered, release) = slow.hold_next_search();
        let (sink, received, arrived) = collecting_sink();
        let searching = Arc::clone(&host);
        let search = std::thread::spawn(move || {
            crate::runtime::block_on(searching.search("q", sink));
        });
        entered
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the search reaches the slow gadget");

        // Well inside the 10 s the held gadget waits for its release, so
        // a search that sends nothing yet fails on the lines, not on the
        // gadget giving up.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !messages_of(&received).contains(&"inline none".to_owned()) {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if arrived.recv_timeout(left).is_err() {
                break;
            }
        }
        let lines = messages_of(&received);
        release.send(()).expect("the slow gadget waits");
        search.join().expect("the search does not panic");
        lines
    }

    #[test]
    fn an_inline_gadget_answering_nothing_sends_the_none_before_a_slow_gadget_answers() {
        let lines =
            lines_while_a_slow_gadget_answers(MockGadget::new("calc").with_inline_permission());
        assert_eq!(only(&lines, "inline"), ["inline none"], "{lines:?}");
    }

    #[test]
    fn an_inline_gadget_answering_without_a_view_sends_the_none_before_a_slow_gadget_answers() {
        let lines = lines_while_a_slow_gadget_answers(
            MockGadget::new("calc")
                .with_inline_permission()
                .with_search_response(taking_back()),
        );
        assert_eq!(only(&lines, "inline"), ["inline none"], "{lines:?}");
    }

    #[test]
    fn without_an_inline_gadget_the_none_follows_the_catalog_batch() {
        let lines = lines_while_a_slow_gadget_answers(MockGadget::new("plain"));
        assert_eq!(lines, ["results ", "inline none"]);
    }

    #[test]
    fn a_search_without_an_inline_sends_one_definitive_none_before_done() {
        let (host, _, _) = inline_host(vec![(
            ScriptedGadget::new("a", vec![GadgetResponse::Results(vec![])]),
            GadgetSourceKind::User,
        )]);
        let (_, lines) = search_messages(&host, "anything");
        assert_eq!(only(&lines, "inline"), ["inline none"], "{lines:?}");
        let n = lines.len();
        assert_eq!(&lines[n - 2..], ["inline none", "done"]);
    }

    #[test]
    fn an_empty_query_sends_no_inline_message() {
        let (host, _, _) = inline_host(vec![]);
        let (_, lines) = search_messages(&host, "");
        assert_eq!(lines, ["done"]);
    }

    #[test]
    fn a_tie_goes_to_a_bundled_gadget_even_when_its_id_sorts_later() {
        let tied = || {
            vec![
                (
                    ScriptedGadget::new("aaa", vec![offering("aaa", "k", 1_000)]),
                    GadgetSourceKind::User,
                ),
                (
                    ScriptedGadget::new("calculator", vec![offering("calculator", "k", 1_000)]),
                    GadgetSourceKind::System,
                ),
            ]
        };
        let (host, _, _) = inline_host(tied());
        let (_, lines) = search_messages(&host, "x");
        assert_eq!(
            only(&lines, "inline").last().map(String::as_str),
            Some("inline calculator/k")
        );
    }

    #[test]
    fn a_user_gadget_with_the_id_of_a_bundled_one_is_not_bundled() {
        // A release-shaped host has no development ids: a user gadget
        // called `calculator` is somebody else's.
        let (host, _, _) = inline_host(vec![
            (
                ScriptedGadget::new("aaa", vec![offering("aaa", "k", 1_000)]),
                GadgetSourceKind::User,
            ),
            (
                ScriptedGadget::new("calculator", vec![offering("calculator", "k", 1_000)]),
                GadgetSourceKind::User,
            ),
        ]);
        let (_, lines) = search_messages(&host, "x");
        assert_eq!(
            only(&lines, "inline").last().map(String::as_str),
            Some("inline aaa/k")
        );
    }

    #[test]
    fn a_development_gadget_is_bundled_only_when_bundled_toml_lists_it() {
        let build = |listed: &[&str]| {
            let (host, _, _) = inline_host(vec![
                (
                    ScriptedGadget::new("aaa", vec![offering("aaa", "k", 1_000)]),
                    GadgetSourceKind::User,
                ),
                (
                    ScriptedGadget::new("calculator", vec![offering("calculator", "k", 1_000)]),
                    GadgetSourceKind::Dev,
                ),
            ]);
            host.set_bundled_dev_ids(listed.iter().map(|id| (*id).to_owned()).collect());
            let (_, lines) = search_messages(&host, "x");
            only(&lines, "inline").last().cloned()
        };
        assert_eq!(
            build(&["calculator"]).as_deref(),
            Some("inline calculator/k")
        );
        assert_eq!(build(&[]).as_deref(), Some("inline aaa/k"));
    }

    #[test]
    fn the_prefix_path_offers_the_inline_of_its_one_gadget() {
        let (host, _, _) = inline_host(vec![(
            ScriptedGadget::with_prefix("calc", "=", vec![offering("calc", "k", 10)]),
            GadgetSourceKind::User,
        )]);
        let (_, lines) = search_messages(&host, "=1+1");
        assert_eq!(only(&lines, "inline"), ["inline calc/k"], "{lines:?}");
    }

    #[test]
    fn a_refresh_that_changes_the_winner_sends_it_flagged_and_one_that_takes_it_back_sends_none() {
        let gadget = ScriptedGadget::new(
            "r",
            vec![
                offering("r", "first", 500),
                offering("r", "second", 500),
                taking_back(),
            ],
        );
        let (host, _, _) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
        let (received, _) = search_messages(&host, "q");

        crate::runtime::block_on(host.refresh_run("r"));
        crate::runtime::block_on(host.refresh_run("r"));

        let lines = messages_of(&received);
        assert_eq!(
            only(&lines, "inline"),
            [
                "inline r/first",
                "inline r/second (refreshed)",
                "inline none"
            ],
            "{lines:?}"
        );
    }

    #[test]
    fn a_refresh_with_the_same_inline_sends_nothing() {
        let gadget = ScriptedGadget::new("r", vec![offering("r", "k", 500)]);
        let (host, _, _) = inline_host(vec![(gadget, GadgetSourceKind::User)]);
        let (received, _) = search_messages(&host, "q");
        crate::runtime::block_on(host.refresh_run("r"));
        assert_eq!(only(&messages_of(&received), "inline"), ["inline r/k"]);
    }

    #[test]
    fn a_refresh_answer_without_rows_still_updates_the_inline() {
        let gadget =
            ScriptedGadget::new("r", vec![offering("r", "a", 500), offering("r", "b", 500)]);
        let (host, _, _) = inline_host(vec![(gadget, GadgetSourceKind::User)]);
        let (received, _) = search_messages(&host, "q");
        crate::runtime::block_on(host.refresh_run("r"));
        let lines = messages_of(&received);
        assert_eq!(
            only(&lines, "inline").last().map(String::as_str),
            Some("inline r/b (refreshed)")
        );
        assert!(
            only(&lines, "refreshed").is_empty(),
            "no rows tree, no rows batch: {lines:?}"
        );
    }

    #[test]
    fn a_refused_inline_costs_a_note_once_per_two_seconds_and_never_the_rows() {
        let refused = || GadgetResponse::WithInline {
            inline: InlineAnswer::Refused(
                "an inline view needs a title that shows something".into(),
            ),
            results: Some(vec![entry_of("row")]),
        };
        let (host, clock, _) = inline_host(vec![(
            ScriptedGadget::new("calc", vec![refused()]),
            GadgetSourceKind::User,
        )]);

        let (_, first) = search_messages(&host, "a");
        assert!(first.contains(&"results row".to_owned()), "{first:?}");
        assert_eq!(
            only(&first, "note"),
            ["note calc an inline view needs a title that shows something"]
        );

        let (_, second) = search_messages(&host, "ab");
        assert!(
            only(&second, "note").is_empty(),
            "inside the window: {second:?}"
        );
        assert!(second.contains(&"results row".to_owned()));

        clock.advance(std::time::Duration::from_secs(2));
        let (_, third) = search_messages(&host, "abc");
        assert_eq!(only(&third, "note").len(), 1, "{third:?}");
    }

    #[test]
    fn running_the_inline_hands_its_command_to_the_gadget_that_drew_it() {
        let gadget = ScriptedGadget::new("calc", vec![offering("calc", "answer", 900)]);
        let (host, _, services) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
        let (received, _) = search_messages(&host, "q");
        let serial = last_inline_serial(&received).expect("an inline was sent");

        host.execute_inline("calc", "answer", serial, Slot::Primary, None, &*services)
            .expect("runs");

        assert_eq!(gadget.ran(), ["calc-run"]);
    }

    #[test]
    fn an_inline_that_is_not_the_one_on_screen_runs_nothing() {
        let gadget = ScriptedGadget::new("calc", vec![offering("calc", "answer", 900)]);
        let (host, _, services) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
        let (received, _) = search_messages(&host, "q");
        let serial = last_inline_serial(&received).expect("an inline was sent");

        for (key, serial, slot) in [
            ("answer", serial + 1, Slot::Primary),
            ("other", serial, Slot::Primary),
            ("answer", serial, Slot::Secondary),
        ] {
            let effects = host
                .execute_inline("calc", key, serial, slot, None, &*services)
                .expect("a stale inline is dropped quietly");
            assert!(effects.is_empty());
        }
        assert!(gadget.ran().is_empty());

        // A new search drops the inline of the old one.
        let _ = search_messages(&host, "qq");
        host.execute_inline("calc", "answer", serial, Slot::Primary, None, &*services)
            .expect("dropped quietly");
        assert!(
            gadget.ran().is_empty(),
            "the serial belongs to the earlier search"
        );
    }

    #[test]
    fn a_withdrawn_inline_runs_nothing_for_a_key_press_still_on_its_way() {
        let gadget =
            ScriptedGadget::new("calc", vec![offering("calc", "answer", 900), taking_back()]);
        let (host, _, services) = inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
        let (received, _) = search_messages(&host, "q");
        let serial = last_inline_serial(&received).expect("an inline was sent");

        crate::runtime::block_on(host.refresh_run("calc"));
        assert_eq!(
            only(&messages_of(&received), "inline")
                .last()
                .map(String::as_str),
            Some("inline none")
        );
        let effects = host
            .execute_inline("calc", "answer", serial, Slot::Primary, None, &*services)
            .expect("a withdrawn inline is dropped quietly");

        assert!(effects.is_empty());
        assert!(gadget.ran().is_empty(), "{:?}", gadget.ran());
    }

    /// A sink that notes, for each inline message, whether `host` held its
    /// inline lock while the message went out.
    fn lock_watching_sink(
        host: &Arc<GadgetHost>,
    ) -> (Arc<dyn ResultSink>, Arc<Mutex<Vec<String>>>) {
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let kept = Arc::clone(&seen);
        let host = Arc::downgrade(host);
        let sink: Arc<dyn ResultSink> = Arc::new(
            move |message: SearchMessage| -> Result<(), crate::sinks::SinkClosed> {
                if let SearchMessage::Inline(view) = &message
                    && let Some(host) = host.upgrade()
                {
                    let held = matches!(
                        host.inline.try_lock(),
                        Err(std::sync::TryLockError::WouldBlock)
                    );
                    let name = view
                        .as_ref()
                        .map_or("none".to_owned(), |view| view.offer.key.clone());
                    kept.lock()
                        .expect("not poisoned")
                        .push(format!("{name} {}", if held { "held" } else { "free" }));
                }
                Ok(())
            },
        );
        (sink, seen)
    }

    /// Two answers that pick winners one after the other must reach the
    /// launcher in that order, or it shows a view the host no longer
    /// holds. Each message goes out under the lock that picked it, so a
    /// later pick waits for the earlier send.
    #[test]
    fn every_inline_message_goes_out_under_the_lock_that_picked_it() {
        let refreshed = ScriptedGadget::new(
            "r",
            vec![offering("r", "first", 500), offering("r", "second", 500)],
        );
        let prefixed = ScriptedGadget::with_prefix("p", "=", vec![offering("p", "sum", 900)]);
        let (host, _, _) = inline_host(vec![
            (refreshed, GadgetSourceKind::User),
            (prefixed, GadgetSourceKind::User),
        ]);
        let (sink, seen) = lock_watching_sink(&host);

        crate::runtime::block_on(host.search("q", Arc::clone(&sink)));
        crate::runtime::block_on(host.refresh_run("r"));
        crate::runtime::block_on(host.search("=1", Arc::clone(&sink)));
        crate::runtime::block_on(host.search("=", Arc::clone(&sink)));

        let seen = seen.lock().expect("not poisoned").clone();
        assert!(!seen.is_empty());
        assert!(seen.iter().all(|line| line.ends_with(" held")), "{seen:?}");
    }

    // ---- an inline view whose gadget stops --------------------

    /// [`inline_host`] whose gadgets also hold a place in the start
    /// order, as gadgets that started do.
    fn started_inline_host(
        gadgets: Vec<(Arc<ScriptedGadget>, GadgetSourceKind)>,
    ) -> (Arc<GadgetHost>, Arc<RecordingHost>) {
        let (host, _, services) = inline_host(gadgets);
        for slot in &host.slots {
            slot.note_start();
        }
        (host, services)
    }

    fn last_inline(received: &Received) -> Option<String> {
        only(&messages_of(received), "inline").last().cloned()
    }

    #[test]
    fn turning_off_the_gadget_whose_inline_shows_brings_up_the_next_offer() {
        let first = ScriptedGadget::new("a", vec![offering("a", "k", 900)]);
        let (host, services) = started_inline_host(vec![
            (Arc::clone(&first), GadgetSourceKind::User),
            (
                ScriptedGadget::new("b", vec![offering("b", "k", 400)]),
                GadgetSourceKind::User,
            ),
        ]);
        let (received, _) = search_messages(&host, "q");
        let serial = last_inline_serial(&received).expect("an inline was sent");
        assert_eq!(last_inline(&received).as_deref(), Some("inline a/k"));

        host.handle_setting_changed("enabled.a", serde_json::json!(false));

        assert_eq!(
            last_inline(&received).as_deref(),
            Some("inline b/k (refreshed)")
        );
        host.execute_inline("a", "k", serial, Slot::Primary, None, &*services)
            .expect("a withdrawn inline is dropped quietly");
        assert!(first.ran().is_empty(), "{:?}", first.ran());
    }

    #[test]
    fn a_crashed_gadgets_inline_leaves_the_screen() {
        let gadget = ScriptedGadget::new("a", vec![offering("a", "k", 900)]);
        let (host, _) = started_inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
        let (received, _) = search_messages(&host, "q");

        assert!(gadget.crash(), "the crash turns the gadget off");
        // The crash hook's write of the switch comes back from the store.
        host.handle_setting_changed("enabled.a", serde_json::json!(false));

        assert_eq!(last_inline(&received).as_deref(), Some("inline none"));
    }

    #[test]
    fn an_answer_that_arrives_after_its_gadget_stopped_offers_nothing() {
        let gadget = ScriptedGadget::new("a", vec![offering("a", "k", 900)]);
        let (host, _) = started_inline_host(vec![(Arc::clone(&gadget), GadgetSourceKind::User)]);
        let (entered, release) = gadget.hold_next_search();
        let (sink, received, _arrived) = collecting_sink();
        let searching = Arc::clone(&host);
        let search = std::thread::spawn(move || {
            crate::runtime::block_on(searching.search("q", sink));
        });
        entered
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the search reaches the gadget");

        host.handle_setting_changed("enabled.a", serde_json::json!(false));
        release.send(()).expect("the search waits");
        search.join().expect("the search does not panic");

        let lines = messages_of(&received);
        assert!(
            !lines.iter().any(|line| line.starts_with("inline a/")),
            "{lines:?}"
        );
    }

    #[test]
    fn withdrawing_after_the_search_ended_sends_nothing() {
        let (host, _) = started_inline_host(vec![(
            ScriptedGadget::new("a", vec![offering("a", "k", 900)]),
            GadgetSourceKind::User,
        )]);
        let (sink, received, _arrived) = collecting_sink();
        crate::runtime::block_on(host.search("q", Arc::clone(&sink)));
        host.end_search(&sink);
        let sent = messages_of(&received);

        host.handle_setting_changed("enabled.a", serde_json::json!(false));

        assert_eq!(messages_of(&received), sent);
    }

    #[test]
    fn a_withdrawal_into_a_closed_sink_ends_the_search() {
        let (host, _) = started_inline_host(vec![
            (
                ScriptedGadget::new("a", vec![offering("a", "k", 900)]),
                GadgetSourceKind::User,
            ),
            (
                ScriptedGadget::new("b", vec![offering("b", "k", 400)]),
                GadgetSourceKind::User,
            ),
        ]);
        let open = Arc::new(AtomicBool::new(true));
        let still_open = Arc::clone(&open);
        let sink: Arc<dyn ResultSink> = Arc::new(
            move |_message: SearchMessage| -> Result<(), crate::sinks::SinkClosed> {
                if still_open.load(Ordering::SeqCst) {
                    Ok(())
                } else {
                    Err(crate::sinks::SinkClosed)
                }
            },
        );
        crate::runtime::block_on(host.search("q", sink));
        assert!(
            host.refresh.ticket("b").is_some(),
            "the search is on screen"
        );
        open.store(false, Ordering::SeqCst);

        host.handle_setting_changed("enabled.a", serde_json::json!(false));

        assert!(host.refresh.ticket("b").is_none(), "the search ended");
    }

    #[test]
    fn a_host_that_is_gone_withdraws_nothing() {
        let (host, _) = started_inline_host(vec![(
            ScriptedGadget::new("a", vec![offering("a", "k", 900)]),
            GadgetSourceKind::User,
        )]);
        let (received, _) = search_messages(&host, "q");
        let sent = messages_of(&received);
        let hub = Arc::clone(&host.refresh);
        drop(host);

        hub.withdraw("a");

        assert_eq!(messages_of(&received), sent);
    }

    /// A gadget that offers an inline view to every search, and whose
    /// `enable()` waits for the test and then fails.
    struct FailingStart {
        entered: Mutex<std::sync::mpsc::Sender<()>>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
        ran: Arc<Mutex<Vec<String>>>,
    }

    impl ErasedSearch for FailingStart {
        fn search(&self, _query: &str, _prefix: Option<&str>) -> Option<GadgetResponse> {
            Some(offering("failing", "k", 900))
        }

        fn execute(&self, command: &str) -> anyhow::Result<NativeOutcome> {
            self.ran
                .lock()
                .expect("not poisoned")
                .push(command.to_owned());
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for FailingStart {
        fn id(&self) -> &str {
            "failing"
        }

        fn enable(&self) -> anyhow::Result<()> {
            crate::best_effort::discard(
                self.entered.lock().expect("not poisoned").send(()),
                "the test listens",
            );
            self.release
                .lock()
                .expect("not poisoned")
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the test releases the start");
            anyhow::bail!("the start fails")
        }
    }

    #[test]
    fn an_inline_offered_during_a_start_that_fails_leaves_the_screen() {
        let (entered_tx, entered) = std::sync::mpsc::channel();
        let (release, release_rx) = std::sync::mpsc::channel();
        let ran: Arc<Mutex<Vec<String>>> = Arc::default();
        let mut fixture = fixture();
        fixture.add_gadget_of_kind(
            Arc::new(FailingStart {
                entered: Mutex::new(entered_tx),
                release: Mutex::new(release_rx),
                ran: Arc::clone(&ran),
            }),
            GadgetSourceKind::User,
        );
        let services = Arc::clone(&fixture.services);
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let host = Arc::new(fixture.host);
        host.refresh.bind(Arc::downgrade(&host));
        let starting = Arc::clone(&host);
        let start = std::thread::spawn(move || starting.slots[0].start());
        entered
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the start began");

        let (received, _) = search_messages(&host, "q");
        let serial = last_inline_serial(&received).expect("the starting gadget offered");
        release.send(()).expect("the start waits");
        start.join().expect("the start does not panic");

        assert_eq!(last_inline(&received).as_deref(), Some("inline none"));
        host.execute_inline("failing", "k", serial, Slot::Primary, None, &*services)
            .expect("a withdrawn inline is dropped quietly");
        assert!(ran.lock().expect("not poisoned").is_empty());
    }

    fn last_inline_serial(received: &Received) -> Option<u64> {
        received
            .lock()
            .expect("not poisoned")
            .iter()
            .rev()
            .find_map(|message| match message {
                SearchMessage::Inline(Some(view)) => Some(view.serial),
                _ => None,
            })
    }

    #[test]
    fn a_refresh_into_a_closed_sink_ends_the_search() {
        let mut fixture = fixture();
        let (gadget, _sink_slot) = RefreshGadget::new();
        fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
        let host = Arc::new(fixture.host);
        host.refresh.bind(Arc::downgrade(&host));
        host.slots[0].running.store(true, Ordering::SeqCst);
        let open = Arc::new(AtomicBool::new(true));
        let still_open = Arc::clone(&open);
        let sink: Arc<dyn ResultSink> = Arc::new(
            move |_message: SearchMessage| -> Result<(), crate::sinks::SinkClosed> {
                if still_open.load(Ordering::SeqCst) {
                    Ok(())
                } else {
                    Err(crate::sinks::SinkClosed)
                }
            },
        );
        crate::runtime::block_on(host.search("r:weather", sink));
        open.store(false, Ordering::SeqCst);

        crate::runtime::block_on(host.refresh_run("refresher"));
        crate::runtime::block_on(host.refresh_run("refresher"));

        assert_eq!(gadget.calls(), 2, "the second refresh finds no search");
    }

    #[test]
    fn a_rerun_query_effect_of_a_background_call_refreshes_and_goes_no_further() {
        let (_host, _gadget, sink_slot, _sink, received, arrived, services) =
            refreshing_host("r:weather");
        arrived.try_iter().for_each(drop);
        let effect_sink = sink_slot
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host gave the gadget a sink");

        effect_sink.apply("refresher", None, vec![Effect::RerunQuery]);

        arrived
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the refresh arrives");
        assert_eq!(
            titles(&received).last().map(String::as_str),
            Some("refreshed refresher answer 2")
        );
        assert!(
            !services
                .calls()
                .iter()
                .any(|call| call.starts_with("apply_gadget_effects")),
            "{:?}",
            services.calls()
        );
    }

    #[test]
    fn a_refresh_asked_while_the_gadget_answers_a_keystroke_arrives_after_the_keystroke_batch() {
        let mut fixture = fixture();
        let (gadget, sink_slot) = RefreshGadget::new();
        fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
        let context = fixture.context();
        fixture.host.initialize_and_start(context);
        let host = Arc::new(fixture.host);
        host.refresh.bind(Arc::downgrade(&host));
        host.slots[0].running.store(true, Ordering::SeqCst);
        let (sink, received, arrived) = collecting_sink();
        let (entered, release) = gadget.hold_next_search();
        let searching = {
            let host = Arc::clone(&host);
            let sink = Arc::clone(&sink);
            std::thread::spawn(move || crate::runtime::block_on(host.search("r:weather", sink)))
        };
        entered
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the keystroke search started");
        let effect_sink = sink_slot
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host gave the gadget a sink");

        effect_sink.apply("refresher", None, vec![Effect::RerunQuery]);
        release.send(()).expect("the search waits");
        searching.join().expect("the search ends");
        while titles(&received).len() < 3 {
            arrived
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the refresh arrives");
        }

        assert_eq!(
            titles(&received),
            ["results answer 1", "done", "refreshed refresher answer 2"]
        );
    }

    #[test]
    fn an_action_that_asks_for_a_refresh_refreshes() {
        let (host, _gadget, _sink_slot, _sink, received, arrived, services) =
            refreshing_host("r:weather");
        arrived.try_iter().for_each(drop);
        host.slots[0].gadget.set_effect_sink(Arc::new(ServicesSink {
            services: Arc::clone(&services) as Arc<dyn HostServices>,
            problems: Arc::clone(&host.problem_notes),
            refresh: Arc::clone(&host.refresh),
            console: host.console().clone(),
        }));

        let leftover = apply_effects(
            &*services,
            &host.problem_notes,
            &host.refresh,
            &Collector::new(false).log(),
            "refresher",
            EntryPoint::Result,
            vec![Effect::RerunQuery],
        );

        assert!(leftover.is_empty(), "the launcher has nothing to do");
        arrived
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the refresh arrives");
        assert_eq!(
            titles(&received).last().map(String::as_str),
            Some("refreshed refresher answer 2")
        );
    }

    #[test]
    fn a_shortcut_that_asks_for_a_refresh_refreshes() {
        let (host, _gadget, _sink_slot, _sink, received, arrived, services) =
            refreshing_host("r:weather");
        arrived.try_iter().for_each(drop);

        let leftover = apply_effects(
            &*services,
            &host.problem_notes,
            &host.refresh,
            &Collector::new(false).log(),
            "refresher",
            EntryPoint::Shortcut,
            vec![Effect::RerunQuery],
        );

        assert!(leftover.is_empty(), "no launcher is open for a shortcut");
        arrived
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the refresh arrives");
        assert_eq!(
            titles(&received).last().map(String::as_str),
            Some("refreshed refresher answer 2")
        );
    }

    // -------------------------------------------------------
    // Effects of an executed action
    // -------------------------------------------------------

    /// Run the primary action of an entry of a gadget that answers
    /// with `outcome`. Returns the calls the host services saw, the
    /// effects the launcher receives and the records written.
    fn execute_with(
        outcome: NativeOutcome,
    ) -> (Vec<String>, Vec<Effect>, Vec<Arc<crate::console::Record>>) {
        let mut fixture = fixture();
        fixture.add_gadget(Arc::new(
            MockGadget::new("gadget-a").with_execute_response(outcome),
        ));
        let collector = Collector::new(true);
        fixture.host.set_console(collector.log());
        let generation = fixture.host.entry_store.begin_search();
        let mut entry = scored_entry("e1", 1);
        entry.actions = EntryActions {
            primary: Some(Action::labeled("Do", "do-it".to_string())),
            ..EntryActions::new()
        };
        fixture
            .host
            .entry_store
            .insert(generation, "gadget-a", &[entry]);

        let effects = fixture
            .host
            .execute("gadget-a", "e1", Slot::Primary, None, &*fixture.services)
            .expect("executes");
        // The collector's first record announces the console itself.
        let records = collector.records().into_iter().skip(1).collect();
        (fixture.services.calls(), effects, records)
    }

    fn outcome_of(effects: Vec<Effect>) -> NativeOutcome {
        NativeOutcome {
            effects,
            host: None,
        }
    }

    fn open_view(view: &str) -> Effect {
        Effect::OpenView(ViewRequest::named(view))
    }

    /// Assert that exactly one warn about `gadget-a` names `effect` and
    /// `entry_point`.
    fn assert_one_drop_warn(
        records: &[Arc<crate::console::Record>],
        effect: &str,
        entry_point: &str,
    ) {
        assert_eq!(records.len(), 1, "{records:#?}");
        assert_eq!(records[0].level, crate::console::Level::Warn);
        assert_eq!(records[0].gadget.as_deref(), Some("gadget-a"));
        assert_eq!(records[0].target, "gadget.effect");
        assert!(
            records[0].message.contains(effect) && records[0].message.contains(entry_point),
            "{}",
            records[0].message
        );
    }

    /// Execute `slot` of the entry `entry_id` of `gadget-a`, a row with a
    /// primary and an open-settings action, and return the records written.
    fn records_of_executing(entry_id: &str, slot: Slot) -> Vec<Arc<crate::console::Record>> {
        let mut fixture = fixture();
        fixture.add_gadget(Arc::new(MockGadget::new("gadget-a")));
        let collector = Collector::new(true);
        fixture.host.set_console(collector.log());
        let generation = fixture.host.entry_store.begin_search();
        let mut entry = scored_entry(entry_id, 1);
        entry.actions = EntryActions {
            open_settings: Some(Action::unlabeled("settings".to_string())),
            ..EntryActions::new().primary("Do", "do-it".to_string())
        };
        fixture
            .host
            .entry_store
            .insert(generation, "gadget-a", &[entry]);
        fixture
            .host
            .execute("gadget-a", entry_id, slot, None, &*fixture.services)
            .expect("executes");
        collector.records().into_iter().skip(1).collect()
    }

    #[test]
    fn running_a_row_in_the_prefix_of_the_views_warns_that_it_is_not_recorded() {
        let records = records_of_executing("view:picker:a", Slot::Primary);

        let warns: Vec<_> = records
            .iter()
            .filter(|record| record.message.contains("not recorded for frecency"))
            .collect();
        assert_eq!(warns.len(), 1, "{records:#?}");
        assert_eq!(warns[0].level, crate::console::Level::Warn);
    }

    // Opening the settings of a row inspects it and records no use, so the
    // note that the row is not recorded would describe something that did
    // not happen.
    #[test]
    fn opening_the_settings_of_a_row_in_the_prefix_of_the_views_warns_of_nothing() {
        let records = records_of_executing("view:picker:a", Slot::OpenSettings);

        assert!(
            records
                .iter()
                .all(|record| !record.message.contains("not recorded for frecency")),
            "{records:#?}"
        );
    }

    #[test]
    fn executing_an_entry_that_is_not_in_the_store_writes_one_error_about_the_gadget() {
        let mut fixture = fixture();
        fixture.add_gadget(Arc::new(MockGadget::new("gadget-a")));
        let collector = Collector::new(true);
        fixture.host.set_console(collector.log());

        let effects = fixture
            .host
            .execute(
                "gadget-a",
                "missing",
                Slot::Primary,
                None,
                &*fixture.services,
            )
            .expect("executes");

        assert_eq!(effects, []);
        let records: Vec<_> = collector.records().into_iter().skip(1).collect();
        assert_eq!(records.len(), 1, "{records:#?}");
        assert_eq!(records[0].level, crate::console::Level::Error);
        assert_eq!(records[0].gadget.as_deref(), Some("gadget-a"));
        assert_eq!(records[0].target, "gadget.execute");
        assert!(
            records[0].message.contains("'missing'"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn a_quit_outcome_quits_the_host_and_dismisses_the_launcher() {
        let (calls, effects, records) = execute_with(NativeOutcome::quit());

        assert_eq!(calls, vec!["quit"]);
        assert_eq!(effects, [Effect::Dismiss]);
        assert_eq!(records.len(), 0, "{records:#?}");
    }

    #[test]
    fn a_show_settings_outcome_opens_settings_without_a_section() {
        let (calls, effects, _) = execute_with(NativeOutcome::show_settings());

        assert_eq!(calls, vec!["show_settings None"]);
        assert_eq!(effects, [Effect::Dismiss]);
    }

    #[test]
    fn a_show_devtools_outcome_opens_the_developer_tools() {
        let (calls, effects, _) = execute_with(NativeOutcome::show_devtools());

        assert_eq!(calls, vec!["show_devtools"]);
        assert_eq!(effects, [Effect::Dismiss]);
    }

    #[test]
    fn an_open_settings_effect_opens_the_section_of_the_gadget_and_dismisses() {
        let (calls, effects, records) = execute_with(NativeOutcome::open_settings());

        assert_eq!(calls, vec!["show_settings Some(\"gadget-a\")"]);
        assert_eq!(effects, [Effect::Dismiss]);
        assert_eq!(records.len(), 0, "{records:#?}");
    }

    #[test]
    fn a_dismiss_outcome_asks_nothing_of_the_host() {
        let (calls, effects, records) = execute_with(NativeOutcome::dismiss());

        assert!(calls.is_empty());
        assert_eq!(effects, [Effect::Dismiss]);
        assert_eq!(records.len(), 0, "{records:#?}");
    }

    #[test]
    fn an_outcome_without_effects_reaches_the_launcher_as_an_empty_list() {
        let (calls, effects, records) = execute_with(NativeOutcome::none());

        assert!(calls.is_empty());
        assert_eq!(effects, []);
        assert_eq!(records.len(), 0, "{records:#?}");
    }

    #[test]
    fn a_result_action_keeps_open_view_and_show_message_for_the_launcher() {
        for kept in [
            vec![open_view("history")],
            vec![Effect::ShowMessage("done".into())],
        ] {
            let (calls, effects, records) = execute_with(outcome_of(kept.clone()));

            assert!(calls.is_empty());
            assert_eq!(effects, kept);
            assert_eq!(records.len(), 0, "{records:#?}");
        }
    }

    #[test]
    fn many_messages_of_a_result_action_reach_the_launcher_as_the_first_with_one_record() {
        let mut answer = vec![Effect::ShowMessage("first".into())];
        answer.extend(std::iter::repeat_n(Effect::ShowMessage("more".into()), 999));

        let (_, effects, records) = execute_with(outcome_of(answer));

        assert_eq!(effects, [Effect::ShowMessage("first".into())]);
        assert_one_drop_warn(&records, "show-message", "result");
        assert!(records[0].message.contains("999"), "{}", records[0].message);
    }

    #[test]
    fn a_message_beside_a_dismiss_or_a_view_is_dropped_with_one_record() {
        let message = || Effect::ShowMessage("lost".into());
        for (answer, launcher_gets) in [
            (vec![message(), Effect::Dismiss], vec![Effect::Dismiss]),
            (vec![Effect::Dismiss, message()], vec![Effect::Dismiss]),
            (vec![open_view("v"), message()], vec![open_view("v")]),
            (vec![message(), Effect::OpenSettings], vec![Effect::Dismiss]),
        ] {
            let (_, effects, records) = execute_with(outcome_of(answer.clone()));

            assert_eq!(effects, launcher_gets, "{answer:?}");
            assert_one_drop_warn(&records, "show-message", "result");
        }
    }

    #[test]
    fn a_result_action_drops_each_effect_it_cannot_honour_with_one_warn() {
        for effect in [
            Effect::CloseView,
            Effect::SetQuery("q".into()),
            Effect::Select("k".into()),
            Effect::Extension {
                kind: "x".into(),
                args: Vec::new(),
            },
        ] {
            let name = effect.name();
            let (calls, effects, records) = execute_with(outcome_of(vec![effect]));

            assert!(calls.is_empty(), "{name}");
            assert_eq!(effects, [], "{name}");
            assert_one_drop_warn(&records, name, "result");
        }
    }

    #[test]
    fn a_result_action_keeps_the_order_of_what_it_keeps() {
        let (_, effects, records) = execute_with(outcome_of(vec![
            open_view("v"),
            Effect::CloseView,
            Effect::Dismiss,
        ]));

        assert_eq!(effects, [open_view("v"), Effect::Dismiss]);
        assert_one_drop_warn(&records, "close", "result");
    }

    #[test]
    fn the_host_share_runs_before_the_effects_and_both_reach_their_targets() {
        let outcome = NativeOutcome {
            effects: Vec::new(),
            host: Some(HostEffect::ShowDevtools),
        };
        let (calls, effects, _) = execute_with(outcome);

        assert_eq!(calls, vec!["show_devtools"]);
        assert_eq!(effects, [Effect::Dismiss]);
    }

    // -------------------------------------------------------
    // Shortcut registration
    // -------------------------------------------------------

    fn registered_keys(services: &RecordingHost) -> Vec<String> {
        services
            .registrations
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|(key, _)| key.clone())
            .collect()
    }

    fn press(services: &RecordingHost, key: &str) {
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

    #[test]
    fn the_launcher_and_active_gadget_shortcuts_are_registered_and_announced() {
        let mut fixture = fixture();
        fixture
            .store
            .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: "things",
            on_press: Mutex::new(None),
        }));

        fixture.host.register_all_shortcuts(&fixture.services());

        assert_eq!(
            registered_keys(&fixture.services),
            vec!["globalShortcut", "gadgets.things.openShortcut"]
        );
        assert_eq!(
            fixture.services.calls(),
            vec!["emit ShortcutProblemsChanged"]
        );
        assert!(fixture.host.shortcut_problems().is_empty());
    }

    #[test]
    fn a_gadget_that_is_switched_off_registers_no_shortcut() {
        let mut fixture = fixture();
        fixture
            .store
            .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: "things",
            on_press: Mutex::new(None),
        }));
        fixture.host.slots[0]
            .enabled
            .store(false, Ordering::Relaxed);

        fixture.host.register_all_shortcuts(&fixture.services());

        assert_eq!(registered_keys(&fixture.services), vec!["globalShortcut"]);
    }

    #[test]
    fn pressing_the_launcher_shortcut_calls_the_launcher_hook() {
        let fixture = fixture();
        fixture
            .store
            .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
        fixture.host.register_all_shortcuts(&fixture.services());

        press(&fixture.services, LAUNCHER_SETTINGS_KEY);

        assert!(
            fixture
                .services
                .calls()
                .contains(&"on_launcher_shortcut".to_string())
        );
    }

    /// Press the shortcut of a gadget that answers with `outcome`.
    /// Returns the calls the host services saw and the records written.
    fn press_shortcut_answering(
        outcome: NativeOutcome,
    ) -> (Vec<String>, Vec<Arc<crate::console::Record>>) {
        let (calls, records, _fixture) = press_shortcut_answering_in(outcome);
        (calls, records)
    }

    /// [`press_shortcut_answering`], and the fixture the press ran in.
    fn press_shortcut_answering_in(
        outcome: NativeOutcome,
    ) -> (Vec<String>, Vec<Arc<crate::console::Record>>, Fixture) {
        press_shortcut_answering_after(outcome, |_| {})
    }

    /// [`press_shortcut_answering_in`] with `prepare` run on the host
    /// before the press.
    fn press_shortcut_answering_after(
        outcome: NativeOutcome,
        prepare: impl FnOnce(&Fixture),
    ) -> (Vec<String>, Vec<Arc<crate::console::Record>>, Fixture) {
        let mut fixture = fixture();
        fixture
            .store
            .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: "things",
            on_press: Mutex::new(Some(outcome)),
        }));
        let collector = Collector::new(true);
        fixture.host.set_console(collector.log());
        fixture.host.register_all_shortcuts(&fixture.services());
        prepare(&fixture);

        press(&fixture.services, "gadgets.things.openShortcut");

        let records = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.effect")
            .collect();
        (fixture.services.calls(), records, fixture)
    }

    #[test]
    fn a_gadget_shortcut_that_asks_for_a_view_shows_the_launcher_on_it() {
        let (calls, records) = press_shortcut_answering(outcome_of(vec![open_view("main")]));

        assert!(
            calls.contains(&"show_view things main None None".to_string()),
            "{calls:?}"
        );
        assert_eq!(records.len(), 0, "{records:#?}");
    }

    #[test]
    fn a_shortcuts_view_keeps_the_argument_and_the_query_it_asked_for() {
        let request = Effect::OpenView(
            crate::commands::types::ViewRequest::named("main")
                .argument("h7")
                .query("2+"),
        );
        let (calls, _) = press_shortcut_answering(outcome_of(vec![request]));

        assert!(
            calls.contains(&r#"show_view things main Some("h7") Some("2+")"#.to_string()),
            "{calls:?}"
        );
    }

    #[test]
    fn a_gadget_shortcut_without_effects_leaves_the_launcher_alone() {
        let (calls, records) = press_shortcut_answering(NativeOutcome::none());

        assert_eq!(calls, vec!["emit ShortcutProblemsChanged"]);
        assert_eq!(records.len(), 0, "{records:#?}");
    }

    #[test]
    fn a_gadget_shortcut_carries_out_the_host_effect_its_outcome_asks_for() {
        for (outcome, effect) in [
            (NativeOutcome::quit(), "quit"),
            (NativeOutcome::show_settings(), "show_settings None"),
            (
                NativeOutcome::open_settings(),
                "show_settings Some(\"things\")",
            ),
            (NativeOutcome::show_devtools(), "show_devtools"),
        ] {
            let (calls, records) = press_shortcut_answering(outcome);

            assert_eq!(
                calls,
                vec![
                    "emit ShortcutProblemsChanged".to_string(),
                    effect.to_string()
                ],
            );
            assert_eq!(records.len(), 0, "{effect}: {records:#?}");
        }
    }

    #[test]
    fn a_gadget_shortcut_drops_the_effects_that_need_a_launcher_with_one_warn_each() {
        for effect in [
            Effect::Dismiss,
            Effect::CloseView,
            Effect::ShowMessage("m".into()),
            Effect::SetQuery("q".into()),
            Effect::Select("k".into()),
            Effect::Extension {
                kind: "x".into(),
                args: Vec::new(),
            },
        ] {
            let name = effect.name();
            let (calls, records) = press_shortcut_answering(outcome_of(vec![effect]));

            assert_eq!(calls, vec!["emit ShortcutProblemsChanged"], "{name}");
            assert_eq!(records.len(), 1, "{name}: {records:#?}");
            assert_eq!(records[0].level, crate::console::Level::Warn);
            assert_eq!(records[0].gadget.as_deref(), Some("things"));
            assert!(
                records[0].message.contains(name) && records[0].message.contains("shortcut"),
                "{}",
                records[0].message
            );
        }
    }

    #[test]
    fn a_thousand_repeats_of_a_dropped_effect_write_one_warn_with_the_count() {
        let (calls, records) = press_shortcut_answering(outcome_of(vec![Effect::CloseView; 1_000]));

        assert_eq!(calls, vec!["emit ShortcutProblemsChanged"]);
        assert_eq!(records.len(), 1, "{} records", records.len());
        assert_eq!(records[0].level, crate::console::Level::Warn);
        assert!(
            records[0].message.contains("1000") && records[0].message.contains("close"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn different_dropped_effects_write_one_warn_each_in_the_order_they_came() {
        let (_, records) = press_shortcut_answering(outcome_of(vec![
            Effect::CloseView,
            Effect::ShowMessage("a".into()),
            Effect::CloseView,
            Effect::ShowMessage("b".into()),
            Effect::CloseView,
        ]));

        assert_eq!(records.len(), 2, "{records:#?}");
        assert!(records[0].message.contains("3") && records[0].message.contains("close"));
        assert!(
            records[1].message.contains("2") && records[1].message.contains("show-message"),
            "{}",
            records[1].message
        );
    }

    #[test]
    fn a_failing_gadget_shortcut_handler_does_not_reach_the_host() {
        let mut fixture = fixture();
        fixture
            .store
            .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: "things",
            on_press: Mutex::new(None),
        }));
        fixture.host.register_all_shortcuts(&fixture.services());

        press(&fixture.services, "gadgets.things.openShortcut");

        assert_eq!(
            fixture.services.calls(),
            vec!["emit ShortcutProblemsChanged"]
        );
    }

    #[test]
    fn a_combo_the_services_refuse_becomes_a_rejected_problem_for_its_key() {
        let mut fixture = fixture();
        fixture
            .store
            .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: "things",
            on_press: Mutex::new(None),
        }));
        fixture
            .services
            .refuse
            .lock()
            .expect("not poisoned")
            .insert(
                "gadgets.things.openShortcut".to_string(),
                "held by another app".to_string(),
            );

        fixture.host.register_all_shortcuts(&fixture.services());

        assert_eq!(registered_keys(&fixture.services), vec!["globalShortcut"]);
        assert!(matches!(
            fixture
                .host
                .shortcut_problems()
                .get("gadgets.things.openShortcut"),
            Some(ShortcutProblem::Rejected { error }) if error.to_string() == "held by another app"
        ));
    }

    #[test]
    fn a_missing_or_invalid_launcher_combo_is_a_problem_and_nothing_is_registered() {
        let fixture = fixture();

        fixture.host.register_all_shortcuts(&fixture.services());
        assert_eq!(
            fixture.host.shortcut_problems().get(LAUNCHER_SETTINGS_KEY),
            Some(&ShortcutProblem::Missing)
        );

        fixture
            .store
            .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("NotAKey+++"));
        fixture.host.register_all_shortcuts(&fixture.services());
        assert!(matches!(
            fixture.host.shortcut_problems().get(LAUNCHER_SETTINGS_KEY),
            Some(ShortcutProblem::Invalid { .. })
        ));
        assert!(registered_keys(&fixture.services).is_empty());
    }

    // -------------------------------------------------------
    // Registration the host could not carry out, and the reactor
    // -------------------------------------------------------

    use crate::host::testing::{RegisterBehaviour, RegisterScript};

    /// A fixture with a launcher combo and one `ShortcutGadget` per id,
    /// each with its own combo, so no two collide.
    fn fixture_with_shortcuts(gadgets: &[(&'static str, &str)]) -> Fixture {
        let mut fixture = fixture();
        fixture
            .store
            .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+Space"));
        for (id, combo) in gadgets {
            fixture.store.set(
                &format!("gadgets.{id}.openShortcut"),
                serde_json::json!(combo),
            );
            fixture.add_gadget(Arc::new(ShortcutGadget {
                id,
                on_press: Mutex::new(None),
            }));
        }
        fixture
    }

    fn script(
        fixture: &Fixture,
        script: impl Fn(usize) -> RegisterBehaviour + Send + Sync + 'static,
    ) {
        let script: RegisterScript = Arc::new(script);
        *fixture
            .services
            .register_script
            .lock()
            .expect("not poisoned") = Some(script);
    }

    fn rejection(fixture: &Fixture, key: &str) -> Option<String> {
        match fixture.host.shortcut_problems().remove(key) {
            Some(ShortcutProblem::Rejected { error }) => Some(error.to_string()),
            _ => None,
        }
    }

    fn current_thread_runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread runtime builds")
    }

    /// The pieces of a reactor test: the host and its services behind
    /// `Arc`s, and the channel the test owns, so that dropping the sender
    /// ends the loop.
    struct Reactor {
        host: Arc<GadgetHost>,
        services: Arc<dyn HostServices>,
        signals: mpsc::Sender<()>,
        receiver: mpsc::Receiver<()>,
    }

    fn reactor_of(fixture: Fixture) -> (Reactor, Arc<RecordingHost>) {
        let (signals, receiver) = mpsc::channel(1);
        let services = fixture.services();
        let recording = Arc::clone(&fixture.services);
        (
            Reactor {
                host: Arc::new(fixture.host),
                services,
                signals,
                receiver,
            },
            recording,
        )
    }

    #[test]
    fn the_reactor_does_not_starve_other_tasks_while_registering() {
        let fixture = fixture_with_shortcuts(&[]);
        let order = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let (entered, entered_receiver) = tokio::sync::oneshot::channel::<()>();
        let entered = Mutex::new(Some(entered));
        let recorded = Arc::clone(&order);
        script(&fixture, move |_| {
            recorded.lock().expect("not poisoned").push("registering");
            if let Some(entered) = entered.lock().expect("not poisoned").take() {
                crate::best_effort::discard(entered.send(()), "the test waits for it");
            }
            // The bound is a safety net: a reactor that blocks its only
            // thread here makes the wait run out instead of hanging.
            let released = gate
                .lock()
                .expect("not poisoned")
                .recv_timeout(std::time::Duration::from_secs(2))
                .is_ok();
            recorded.lock().expect("not poisoned").push(if released {
                "released"
            } else {
                "timed out"
            });
            RegisterBehaviour::Apply
        });
        let reactor = reactor_of(fixture).0;

        // The reactor and this future share the runtime's one thread. The
        // registration itself runs where `crate::runtime::spawn_blocking`
        // puts it, on the process-wide runtime's pool.
        current_thread_runtime().block_on(async {
            let task = tokio::spawn(run_shortcut_reactor(
                reactor.host,
                reactor.services,
                reactor.receiver,
            ));
            reactor.signals.send(()).await.expect("the reactor listens");
            entered_receiver.await.expect("the registration started");
            order.lock().expect("not poisoned").push("other ran");
            release.send(()).expect("the registration waits");
            drop(reactor.signals);
            task.await.expect("the reactor ended");
        });

        assert_eq!(
            *order.lock().expect("not poisoned"),
            vec!["registering", "other ran", "released"]
        );
    }

    #[test]
    fn an_unanswered_registration_keeps_what_did_not_change() {
        let fixture = fixture_with_shortcuts(&[("a", "Alt+KeyA"), ("b", "Alt+KeyB")]);
        fixture
            .services
            .refuse
            .lock()
            .expect("not poisoned")
            .insert(
                "gadgets.a.openShortcut".to_string(),
                "held by another app".to_string(),
            );
        script(&fixture, |call| match call {
            0 => RegisterBehaviour::Apply,
            _ => RegisterBehaviour::Unanswered { applied: false },
        });
        fixture.host.register_all_shortcuts(&fixture.services());
        assert_eq!(
            rejection(&fixture, "gadgets.a.openShortcut").as_deref(),
            Some("held by another app")
        );

        // The launcher combo changes and a gadget with a combo of its own
        // appears, then the host does not answer.
        fixture
            .store
            .set(LAUNCHER_SETTINGS_KEY, serde_json::json!("Alt+KeyL"));
        let mut fixture = fixture;
        fixture
            .store
            .set("gadgets.c.openShortcut", serde_json::json!("Alt+KeyC"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: "c",
            on_press: Mutex::new(None),
        }));
        fixture.host.register_all_shortcuts(&fixture.services());

        assert_eq!(
            rejection(&fixture, "gadgets.a.openShortcut").as_deref(),
            Some("held by another app"),
            "an unchanged key keeps the state it had"
        );
        assert_eq!(
            rejection(&fixture, "gadgets.b.openShortcut"),
            None,
            "an unchanged key that worked still does"
        );
        for changed in [LAUNCHER_SETTINGS_KEY, "gadgets.c.openShortcut"] {
            assert_eq!(
                rejection(&fixture, changed).as_deref(),
                Some("the app did not answer in time"),
                "{changed} was not registered"
            );
        }
        assert_eq!(
            fixture.services.calls(),
            vec![
                "emit ShortcutProblemsChanged",
                "emit ShortcutProblemsChanged"
            ]
        );
    }

    #[test]
    fn a_planning_problem_survives_an_unanswered_registration() {
        let fixture = fixture_with_shortcuts(&[("a", "Alt+Space")]);
        script(&fixture, |_| RegisterBehaviour::Unanswered {
            applied: false,
        });

        fixture.host.register_all_shortcuts(&fixture.services());

        assert_eq!(
            fixture
                .host
                .shortcut_problems()
                .get("gadgets.a.openShortcut"),
            Some(&ShortcutProblem::TakenBy {
                label: LAUNCHER_SHORTCUT_LABEL.to_string()
            })
        );
    }

    #[test]
    fn a_first_registration_that_is_not_answered_marks_every_requested_key() {
        let fixture = fixture_with_shortcuts(&[("a", "Alt+KeyA")]);
        script(&fixture, |_| RegisterBehaviour::Unanswered {
            applied: false,
        });

        fixture.host.register_all_shortcuts(&fixture.services());

        for key in [LAUNCHER_SETTINGS_KEY, "gadgets.a.openShortcut"] {
            assert_eq!(
                rejection(&fixture, key).as_deref(),
                Some("the app did not answer in time"),
                "{key}"
            );
        }
        assert_eq!(fixture.host.shortcut_problems().len(), 2);
    }

    #[test]
    fn the_reactor_tries_once_more_after_an_unanswered_registration() {
        let fixture = fixture_with_shortcuts(&[]);
        fixture
            .services
            .refuse
            .lock()
            .expect("not poisoned")
            .insert(
                LAUNCHER_SETTINGS_KEY.to_string(),
                "held by another app".to_string(),
            );
        script(&fixture, |call| match call {
            1 => RegisterBehaviour::Unanswered { applied: true },
            _ => RegisterBehaviour::Apply,
        });
        fixture.host.register_all_shortcuts(&fixture.services());
        assert!(rejection(&fixture, LAUNCHER_SETTINGS_KEY).is_some());
        // The OS lets go of the combo, and the next registration does not
        // answer in time although it registered.
        fixture
            .services
            .refuse
            .lock()
            .expect("not poisoned")
            .clear();
        let (reactor, services) = reactor_of(fixture);
        let host = Arc::clone(&reactor.host);

        current_thread_runtime().block_on(async {
            let task = tokio::spawn(run_shortcut_reactor(
                reactor.host,
                reactor.services,
                reactor.receiver,
            ));
            reactor.signals.send(()).await.expect("the reactor listens");
            drop(reactor.signals);
            task.await.expect("the reactor ended");
        });

        assert!(host.shortcut_problems().is_empty(), "the retry settled it");
        assert_eq!(
            services
                .register_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            3
        );
        assert_eq!(
            services
                .registrations
                .lock()
                .expect("not poisoned")
                .iter()
                .map(|(key, _)| key.clone())
                .collect::<Vec<_>>(),
            vec![LAUNCHER_SETTINGS_KEY]
        );
    }

    #[test]
    fn the_reactor_does_not_retry_a_retry() {
        let fixture = fixture_with_shortcuts(&[]);
        script(&fixture, |_| RegisterBehaviour::Unanswered {
            applied: false,
        });
        let (reactor, services) = reactor_of(fixture);

        current_thread_runtime().block_on(async {
            let task = tokio::spawn(run_shortcut_reactor(
                reactor.host,
                reactor.services,
                reactor.receiver,
            ));
            reactor.signals.send(()).await.expect("the reactor listens");
            drop(reactor.signals);
            task.await.expect("the reactor ended");
        });

        assert_eq!(
            services
                .register_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            2,
            "one round and one retry"
        );
    }

    #[test]
    fn the_reactor_survives_a_registration_that_panics() {
        let fixture = fixture_with_shortcuts(&[]);
        let (entered, entered_receiver) = tokio::sync::oneshot::channel::<()>();
        let entered = Mutex::new(Some(entered));
        script(&fixture, move |call| {
            if call == 0 {
                if let Some(entered) = entered.lock().expect("not poisoned").take() {
                    crate::best_effort::discard(entered.send(()), "the test waits for it");
                }
                return RegisterBehaviour::Panic;
            }
            RegisterBehaviour::Apply
        });
        let (reactor, services) = reactor_of(fixture);

        current_thread_runtime().block_on(async {
            let task = tokio::spawn(run_shortcut_reactor(
                reactor.host,
                reactor.services,
                reactor.receiver,
            ));
            reactor.signals.send(()).await.expect("the reactor listens");
            // The second signal comes while the first registration runs,
            // after the loop drained its queue, so it is a round of its own.
            entered_receiver.await.expect("the registration started");
            reactor.signals.send(()).await.expect("the reactor listens");
            drop(reactor.signals);
            task.await.expect("the reactor ended");
        });

        assert_eq!(
            services
                .register_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            2
        );
        assert_eq!(
            services.registrations.lock().expect("not poisoned").len(),
            1
        );
    }
}
