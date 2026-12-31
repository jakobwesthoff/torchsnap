// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The live instance of a bridge and the rules of its slot.

use super::*;

/// What the record says when the instance leaves its slot (a turn-off, a
/// failed start) and takes the note of a slow call that still runs.
const TURNED_OFF_RESOLVED: &str = "The gadget stopped running while a call of it ran long.";

/// What the record says when a crash takes the note of a slow call; the
/// crash has a note of its own.
const CRASHED_RESOLVED: &str = "The gadget crashed while a call of it ran long.";

/// The live guest instance of a bridge and what it takes to tear it down.
pub(super) struct InstanceSlot {
    pub(super) gadget_id: GadgetId,
    /// Mints the ids of the gadget's view sessions across its instances.
    pub(super) session_ids: Arc<AtomicU64>,
    /// Resolves WIT `app-icon` entry icons to cached icon paths.
    /// Present iff the gadget holds the `icon-cache` capability;
    /// `None` otherwise, in which case `AppIcon` entries are
    /// dropped with a warning when the catalog is read and when a
    /// search answer is converted.
    pub(super) app_icons: Option<torchsnap_gadget_services::images::icons::AppIconResolver>,
    /// Draws the launchable icons of rows. Present with the `launchables`
    /// permission.
    pub(super) launchables: Option<Arc<torchsnap_gadget_services::caps::LaunchablesCap>>,
    /// The gadget's package. An instance reads its assets from it, and
    /// the views' trees name image files of it. The
    /// `GadgetSourceRegistry` holds the same source, from which the app
    /// reads gadget icon files.
    pub(super) source: Arc<dyn GadgetSource + Send + Sync>,
    pub(super) gadget_name: String,
    /// Disk-cached compiled component with lazy acquire/release.
    /// Owns the `Arc<WasmRuntime>` reference internally.
    pub(super) cached: Mutex<CachedComponent>,
    /// Live guest instance, or `None` while disabled or crashed.
    ///
    /// **Lock discipline**: never call into the guest while
    /// holding this lock. Every access is
    /// `lock → Arc::clone → drop lock → call`, so the lock
    /// only covers slot creation / teardown. The
    /// `WasmGadgetInstance`'s inner store mutex is what
    /// serializes guest calls.
    pub(super) instance: Mutex<Option<Arc<WasmGadgetInstance>>>,
    pub(super) caps: Arc<torchsnap_gadget_services::caps::ProvisionedCaps>,
    /// Console handle whose records are about this gadget.
    pub(super) console: Log,
    /// Set when a crash took the instance, cleared when the next one is
    /// built. Calls that find the slot empty while it is set are the
    /// expected tail of the crash.
    pub(super) crashed: AtomicBool,
    /// Where the host wants to hear about a crash.
    pub(super) crash_hook:
        std::sync::OnceLock<torchsnap_gadget_services::host_api::gadget_contract::CrashHook>,
    /// The host's notes about the gadget, for host code of its runtime.
    pub(super) host_notes:
        std::sync::OnceLock<torchsnap_gadget_services::host_api::gadget_status::HostNotes>,
    /// Where the effects of the gadget's background calls go.
    pub(super) effect_sink: std::sync::OnceLock<
        Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink>,
    >,
    /// Numbers the requests of every instance this slot builds, so a request
    /// id never repeats and an old instance cannot reach a newer table.
    pub(super) request_ids: Arc<AtomicU64>,
    /// The lane of the live instance. Built and dropped with it.
    pub(super) lane: Mutex<Option<Arc<GuestLane>>>,
    /// Added to a lane caller's answer wait before it gives up: the lane's
    /// own default, unless a test scales it down.
    pub(super) lane_answer_margin: std::time::Duration,
    /// The prefixes the running gadget described. Empty while it does not
    /// run, so the host routes nothing to it.
    pub(super) prefixes: std::sync::RwLock<Arc<[String]>>,
    /// The views the running gadget described, kept and cleared with its
    /// prefixes.
    pub(super) views: std::sync::RwLock<Arc<[ViewInfo]>>,
    /// The catalog of the instance in the slot, set and cleared with it.
    /// The catalog search reads it here and not through `instance`, whose
    /// lock a start holds while it compiles and instantiates the component.
    pub(super) published: std::sync::RwLock<Option<Arc<PublishedCatalog>>>,
    /// Set while `enable()` runs, so a switch that goes off meanwhile can
    /// cut the start.
    pub(super) starting: AtomicBool,
    /// Set by a cut of the running start. The start may be opening its
    /// database or building its instance, which no cut of an instance can
    /// reach yet: the migrations read it while they run, and the start
    /// looks here before it opens the database and once the instance is in
    /// the slot.
    pub(super) abort_requested: Arc<AtomicBool>,
    /// A search of the gadget was skipped because a call of it ran long or
    /// it was starting. When that call or the start ends, the host is asked
    /// to search the gadget again for the query on screen.
    pub(super) search_owed: AtomicBool,
    /// Set when the last `enable()` failed, until the next one begins. The
    /// host turns the gadget off only once `enable()` returned, so calls
    /// that passed its gate before find the slot empty.
    pub(super) start_failed: AtomicBool,
    /// Told where a start has got to, so a test can hold or cut it there,
    /// and of each instance's request table. The instances share it.
    pub(super) probe: Arc<dyn StartProbe>,
}

impl InstanceSlot {
    /// What the icon gate knows of this gadget.
    pub(super) fn icon_grants(&self) -> crate::bindings::IconGrants<'_> {
        crate::bindings::IconGrants {
            gadget: &self.gadget_id,
            launchables: self.launchables.as_deref(),
            app_icons: self.app_icons.as_ref().map(|resolver| {
                resolver as &dyn torchsnap_gadget_services::images::icons::ResolveAppIcon
            }),
            favicons: self.caps.website_metadata.is_some(),
        }
    }

    /// Return a clone of the live instance, creating one
    /// via `runtime.instantiate` if the slot is empty.
    pub(super) fn ensure_instance(self: &Arc<Self>) -> anyhow::Result<Arc<WasmGadgetInstance>> {
        let mut slot = self.instance.lock().expect("instance slot not poisoned");
        if let Some(existing) = slot.as_ref() {
            return Ok(Arc::clone(existing));
        }

        self.probe.instantiating();

        let instance = self
            .cached
            .lock()
            .expect("cached component not poisoned")
            .instantiate(Arc::clone(&self.caps))
            .with_context(|| format!("instantiate WASM gadget `{}`", self.gadget_id))?;

        // The table needs the lane to report a finished request and the
        // lane needs the instance, so the lane is bound to the table's link
        // last.
        let link = Arc::new(LaneLink::default());
        let clock: Arc<dyn crate::runtime::clock::Clock> = Arc::new(SystemClock);
        let table = Arc::new(RequestTable::new(
            Arc::clone(&self.request_ids),
            Arc::clone(&clock),
            {
                let link = Arc::clone(&link);
                move |completion| link.completed(completion)
            },
        ));
        instance.set_requests(Arc::clone(&table));
        if let Some(notes) = self.host_notes.get() {
            instance.set_host_notes(notes.clone());
        }
        // A search skipped behind a long call is owed until the last call of
        // the instance ends.
        instance.set_on_idle({
            let slot = Arc::downgrade(self);
            move || {
                if let Some(slot) = slot.upgrade() {
                    slot.pay_owed_search();
                }
            }
        });
        // Before the start, which publishes the first catalog.
        if let Some(sink) = self.effect_sink.get() {
            instance.published().set_sink(Arc::clone(sink));
        }
        self.probe.instance_built(&table);
        instance.set_probe(Arc::clone(&self.probe));
        let arc = Arc::new(instance);
        let links: Arc<dyn SlotLinks> = Arc::clone(self) as Arc<dyn SlotLinks>;
        // Held until the gadget has started and answered its first update,
        // so nothing reaches it half-started.
        let target = GuestTarget::new(
            Arc::clone(&arc),
            table,
            Arc::downgrade(&links),
            Arc::clone(&clock),
            self.console.clone(),
            SubscriptionSources {
                timers: Arc::new(torchsnap_base::recurring::RuntimeTimers),
                link: Arc::clone(&link),
                clipboard: self
                    .caps
                    .clipboard_watch
                    .as_ref()
                    .map(|cap| (Arc::clone(cap), self.host_notes.get().cloned())),
            },
            ViewTrees {
                gadget_id: self.gadget_id.clone(),
                app_icons: self.app_icons.clone(),
                favicons: self.icon_grants().favicons,
                // A new instance brings a new intake, so a reload or an update
                // reads the package's files afresh.
                images: crate::view_images::ImageIntake::new(
                    Some({
                        let source = Arc::clone(&self.source);
                        Arc::new(move |path: &str, cap: u64| source.read_file_capped(path, cap))
                    }),
                    Some(crate::view_images::database_blobs(&arc)),
                ),
                markdown: crate::view_markdown::MarkdownIntake::default(),
                opener: self.caps.opener.clone(),
                settings_sessions: Default::default(),
            },
        );
        let lane = Arc::new(GadgetLane::new_held(
            Arc::new(target),
            clock,
            Arc::new(torchsnap_base::recurring::RuntimeTimers),
            LaneConfig {
                answer_margin: self.lane_answer_margin,
                ..LaneConfig::default()
            },
            Arc::clone(&self.session_ids),
        ));
        link.bind(&lane);
        arc.set_notify({
            let link = Arc::clone(&link);
            Arc::new(move |session, message| link.notify(session, message))
        });
        *self.lane.lock().expect("lane slot not poisoned") = Some(lane);

        *self.published.write().expect("catalog slot not poisoned") =
            Some(Arc::clone(arc.published()));
        *slot = Some(Arc::clone(&arc));
        self.crashed.store(false, Ordering::Relaxed);
        Ok(arc)
    }

    pub(super) fn take_instance(&self) -> Option<Arc<WasmGadgetInstance>> {
        self.drop_lane(EndReason::Disabled);
        let taken = self
            .instance
            .lock()
            .expect("instance slot not poisoned")
            .take();
        if let Some(instance) = &taken {
            instance.retire_slow_report(TURNED_OFF_RESOLVED);
        }
        taken
    }

    /// Ends everything that belongs to the instance that leaves: queued
    /// jobs are dropped and nothing new is accepted, the timers stop, the
    /// requests the gadget started are cancelled and its prefixes no longer
    /// route. The open views hear `Ended` for `reason`. A call that runs
    /// finishes. Returns the lane it took, which a disable waits for.
    fn drop_lane(&self, reason: EndReason) -> Option<Arc<GuestLane>> {
        let lane = self.lane.lock().expect("lane slot not poisoned").take();
        if let Some(lane) = &lane {
            lane.close_with(reason);
            lane.target().shutdown();
        }
        *self.prefixes.write().expect("prefixes not poisoned") = Arc::from([]);
        *self.views.write().expect("views not poisoned") = Arc::from([]);
        *self.published.write().expect("catalog slot not poisoned") = None;
        lane
    }

    /// Tears down an instance whose start failed after the slot built it.
    /// The guest's `disable` runs only when the store is healthy and the
    /// guest had started, so a gadget that already spawned tasks gets to
    /// stop them.
    pub(super) fn fail_start(&self, instance: Arc<WasmGadgetInstance>, guest_started: bool) {
        let _ = self.take_instance();
        if guest_started {
            torchsnap_base::best_effort::discard(
                instance.disable(),
                "the instance records its own failures in the console",
            );
        }
        instance.clear_caps();
    }

    pub(super) fn current_instance(&self) -> Option<Arc<WasmGadgetInstance>> {
        self.instance
            .lock()
            .expect("instance slot not poisoned")
            .as_ref()
            .map(Arc::clone)
    }

    pub(super) fn lane(&self) -> Option<Arc<GuestLane>> {
        self.lane.lock().expect("lane slot not poisoned").clone()
    }

    pub(super) fn release_component(&self) {
        self.cached
            .lock()
            .expect("cached component not poisoned")
            .release();
    }

    /// Tear down `failed` after one of its calls ended in `error`, a
    /// [`GuestCallFailed`]: wasmtime poisoned the store, so every later
    /// call into it would fail. Returns whether this call did the
    /// teardown; `false` means `failed` was no longer the slot's instance
    /// (a disable, another crash or a newer instance got there first) and
    /// nothing happened.
    ///
    /// Taking the instance out of the slot is what decides who tears
    /// down, so a crash and a disable at the same moment tear down once.
    /// The guest's own `disable()` is not called: it would fail on the
    /// poisoned store.
    pub(super) fn quarantine(
        &self,
        failed: &Arc<WasmGadgetInstance>,
        error: &anyhow::Error,
    ) -> bool {
        let failed_call = error
            .chain()
            .find_map(|link| link.downcast_ref::<GuestCallFailed>());

        // A call that only found the store poisoned by an earlier failure
        // is not the crash. The call that poisoned it owns the failure: a
        // trap in `enable()`, for one, is a failed start that `enable()`
        // reports itself, and the search that waited behind it must not
        // turn it into a crash.
        if failed_call.is_some_and(|call| call.trap() == Some(wasmtime::Trap::CannotEnterComponent))
        {
            return false;
        }

        {
            let mut stored = self.instance.lock().expect("instance slot not poisoned");
            if !stored
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, failed))
            {
                return false;
            }
            *stored = None;
            // Before the lane closes: a caller whose job the close drops
            // reads the flag to say why.
            self.crashed.store(true, Ordering::Relaxed);
            self.drop_lane(EndReason::Crashed);
        }

        failed.retire_slow_report(CRASHED_RESOLVED);
        failed.clear_caps();
        self.release_component();

        let (cause, trap) = match failed_call {
            Some(failed_call) => (
                failed_call.to_string(),
                format!("{:#}", failed_call.cause()),
            ),
            None => (format!("{error:#}"), format!("{error:?}")),
        };

        // The call that trapped is one operation. Its crash records join
        // it, so the operation chip shows the failed call and the crash
        // together.
        let op = failed_call.and_then(GuestCallFailed::op);
        let console = self.console.with_op(op);
        let turned_off = self
            .crash_hook
            .get()
            .is_some_and(|hook| hook(cause.clone(), op));
        if turned_off {
            torchsnap_base::record!(
                console,
                Error,
                "gadget.crash",
                cause = cause,
                trap = trap;
                "{} crashed and was turned off",
                self.gadget_name
            );
        } else {
            torchsnap_base::record!(
                console,
                Error,
                "gadget.crash",
                cause = cause,
                trap = trap;
                "{} crashed",
                self.gadget_name
            );
        }
        true
    }

    /// Marks a skipped search as owed. The skip may come right after the
    /// end it waited for has looked for owed searches, so when `still_busy`
    /// says that end is past, the skip asks for the search itself.
    pub(super) fn owe_search(&self, still_busy: impl FnOnce() -> bool) {
        self.search_owed.store(true, Ordering::SeqCst);
        if !still_busy() {
            self.pay_owed_search();
        }
    }

    /// Asks the host to search the gadget again when a skipped search is
    /// owed, once per skip run.
    pub(super) fn pay_owed_search(&self) {
        if self.search_owed.swap(false, Ordering::SeqCst) {
            self.honour(None, None, vec![torchsnap_gadget_ui::Effect::RerunQuery]);
        }
    }
}

impl SlotLinks for InstanceSlot {
    fn guest_failed(&self, instance: &Arc<WasmGadgetInstance>, error: &anyhow::Error) {
        self.quarantine(instance, error);
    }

    fn honour(
        &self,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
        op: Option<torchsnap_base::console::OpId>,
        effects: Vec<torchsnap_gadget_ui::Effect>,
    ) {
        match self.effect_sink.get() {
            Some(sink) => sink.apply(&self.gadget_id, stamp, effects),
            None => torchsnap_base::record!(
                self.console.with_op(op),
                Debug,
                "gadget.effect",
                count = effects.len() as u64;
                "No launcher channel for {} effect(s) of a background call",
                effects.len()
            ),
        }
    }
}
