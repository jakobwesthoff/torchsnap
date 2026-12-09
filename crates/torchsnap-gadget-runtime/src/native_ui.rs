// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The lane of a native gadget's views
//
// A native gadget with views gets a `GadgetLane` of its own while it
// runs, which the host builds when the gadget starts and closes before
// its `disable`. Only the sessions use it; the gadget's own events do
// not go through a lane. The target calls the gadget's `ErasedUi` and
// takes each tree through the same validation as a guest's.
// =========================================================

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};
use std::time::{Duration, Instant};
use torchsnap_gadget_manifest::GadgetId;

use torchsnap_gadget_ui::{Effect, ViewInfo};

use super::guest_lane::{ViewTrees, open_view_link, take_images, take_view};
use super::runtime::clock::{Clock, SystemClock};
use super::runtime::lane::{Called, GadgetLane, LaneConfig, LaneTarget, Queued};
use super::runtime::requests::RequestId;
use torchsnap_base::console::{Level, Log, OpId};
use torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink;
use torchsnap_gadget_services::host_api::views::{
    EndReason, ErasedUi, HostView, NativeEvent, NativeReply, OpenView, QueuedEvent, SessionId,
    SessionOutcome, SessionReply, TreeReply, UiQueued, ViewSessions, session_thread,
};

pub type NativeLane = GadgetLane<NativeUiTarget>;

pub struct NativeUiTarget {
    ui: Arc<dyn ErasedUi>,
    gadget_id: GadgetId,
    views: ViewTrees,
    console: Log,
    /// Where the gadget-wide effects of a view call go: the host's sink
    /// for the gadget's background effects.
    sink: Option<Arc<dyn GadgetEffectSink>>,
}

impl NativeUiTarget {
    fn outcome(&self, id: SessionId, reply: Result<NativeReply, String>) -> SessionOutcome {
        let reply = reply.map(|native| {
            for warning in &native.warnings {
                self.warn_session(id, warning);
            }
            let tree = match &native.tree {
                None => TreeReply::Same,
                Some(tree) => take_view(&self.views, &self.console, id, tree),
            };
            let images = take_images(&self.views, &self.console, id, native.images, &tree);
            SessionReply {
                tree,
                effects: native.effects,
                subscriptions: native.subscriptions,
                images,
                wake: Vec::new(),
            }
        });
        SessionOutcome {
            reply,
            wake_gadget: false,
            op: None,
        }
    }
}

impl LaneTarget for NativeUiTarget {
    fn timer_owner(&self) -> String {
        self.gadget_id.as_str().to_owned()
    }

    type Update = ();
    type Stats = ();

    // The lane of a native gadget carries sessions only: nothing queues a
    // gadget-scope job on it.
    fn update(&self, _events: &[Queued]) -> Called<()> {
        Called::from(Ok(()))
    }

    fn stats(&self, _item: &str) -> Result<(), String> {
        Err("a native gadget's view lane has no stats".into())
    }

    fn wants_wake(_update: &()) -> bool {
        false
    }

    fn settle(&self, _events: &[Queued], _op: Option<OpId>, _result: &Result<(), String>) {}

    fn settle_late(
        &self,
        _events: &[Queued],
        _op: Option<OpId>,
        _result: Result<(), String>,
        _took: Duration,
    ) {
    }

    fn deliver(&self, _id: RequestId) -> bool {
        false
    }

    fn end_call(&self) {}

    fn open_session(&self, id: SessionId, request: &OpenView) -> SessionOutcome {
        self.views.begin(id, request.surface);
        self.outcome(id, self.ui.open(id, request))
    }

    fn update_session(
        &self,
        id: SessionId,
        events: &[UiQueued],
        host: &HostView,
    ) -> SessionOutcome {
        // A native view has no requests table, so no completion reaches it.
        let events: Vec<NativeEvent> = events
            .iter()
            .filter_map(|queued| match &queued.event {
                QueuedEvent::Ui(event) => Some(NativeEvent::Ui(event.clone())),
                QueuedEvent::TaskDone(task) => Some(NativeEvent::TaskDone(*task)),
                QueuedEvent::Completed(_) => None,
            })
            .collect();
        self.outcome(id, self.ui.update_events(id, &events, host))
    }

    fn open_link(
        &self,
        link: &torchsnap_gadget_ui::link::ValidLink,
    ) -> Result<(), torchsnap_gadget_services::host_api::views::LinkRefused> {
        open_view_link(&self.views, &self.console, link)
    }

    fn close_session(&self, id: SessionId) {
        self.views.images.forget(id);
        self.views.markdown.forget(id);
        self.views.end(id);
        self.ui.close(id);
    }

    fn honour_view_effects(&self, _op: Option<OpId>, effects: Vec<Effect>) {
        match &self.sink {
            // They are gadget-wide, so they carry no stamp.
            Some(sink) => sink.apply(&self.gadget_id, None, effects),
            None => {
                self.debug("the host gave no effect sink; a view's gadget-wide effects are dropped")
            }
        }
    }

    fn warn(&self, message: &str) {
        self.console.write(
            Level::Warn,
            "gadget.lane",
            message.to_owned(),
            Vec::new(),
            None,
        );
    }

    fn warn_session(&self, session: SessionId, message: &str) {
        self.console.with_thread(session_thread(session)).write(
            Level::Warn,
            "gadget.lane",
            message.to_owned(),
            Vec::new(),
            None,
        );
    }

    fn debug(&self, message: &str) {
        self.console.write(
            Level::Debug,
            "gadget.lane",
            message.to_owned(),
            Vec::new(),
            None,
        );
    }
}

/// Build the lane of a native gadget's views, bound to `ui` for its
/// `notify_all`, and open it.
pub fn native_lane(
    ui: Arc<dyn ErasedUi>,
    gadget_id: &GadgetId,
    console: Log,
    sink: Option<Arc<dyn GadgetEffectSink>>,
    opener: Option<Arc<torchsnap_gadget_services::caps::OpenerCap>>,
    session_ids: Arc<AtomicU64>,
    timers: Arc<dyn super::runtime::lane::Timers>,
) -> Arc<NativeLane> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let target = NativeUiTarget {
        ui: Arc::clone(&ui),
        gadget_id: gadget_id.clone(),
        views: ViewTrees {
            opener,
            ..ViewTrees::new(gadget_id.clone())
        },
        console,
        sink,
    };
    let lane = Arc::new(GadgetLane::new_held(
        Arc::new(target),
        clock,
        timers,
        LaneConfig::default(),
        session_ids,
    ));
    let weak: Weak<NativeLane> = Arc::downgrade(&lane);
    ui.bind(Arc::new({
        let weak = Weak::clone(&weak);
        move |session, message| {
            if let Some(lane) = weak.upgrade() {
                lane.notify(session, message);
            }
        }
    }));
    ui.bind_tasks(Arc::new(move |session, signal| {
        if let Some(lane) = weak.upgrade() {
            lane.native_task(session, signal);
        }
    }));
    lane.open();
    lane
}

/// How long a disable waits for a native view's running call before it
/// leaves the views without their `close`.
const IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// The views of one native gadget as its slot in the host keeps them: the
/// gadget's `ErasedUi`, and the lane while the gadget runs.
pub struct NativeViews {
    ui: Arc<dyn ErasedUi>,
    gadget_id: GadgetId,
    console: Log,
    /// The slot's, so the lane of a later start goes on counting.
    session_ids: Arc<AtomicU64>,
    sink: Mutex<Option<Arc<dyn GadgetEffectSink>>>,
    /// Opens the views' markdown links.
    opener: Mutex<Option<Arc<torchsnap_gadget_services::caps::OpenerCap>>>,
    lane: Mutex<Option<Arc<NativeLane>>>,
    described: RwLock<Arc<[ViewInfo]>>,
}

impl NativeViews {
    pub fn new(ui: Arc<dyn ErasedUi>, gadget_id: &GadgetId, console: Log) -> Self {
        Self {
            ui,
            gadget_id: gadget_id.clone(),
            console,
            session_ids: Arc::default(),
            sink: Mutex::new(None),
            opener: Mutex::new(None),
            lane: Mutex::new(None),
            described: RwLock::new(Arc::from([])),
        }
    }

    /// Where the gadget-wide effects of the views go from the next start on.
    pub fn set_sink(&self, sink: Arc<dyn GadgetEffectSink>) {
        *self.sink.lock().unwrap_or_else(PoisonError::into_inner) = Some(sink);
    }

    /// What opens the views' markdown links from the next start on. A
    /// native gadget is part of the app, so its views may open any link the
    /// link rule passes, which are `http` and `https` ones.
    pub fn set_link_opener(
        &self,
        services: Arc<dyn torchsnap_gadget_services::host_api::host::HostServices>,
    ) {
        let opener = torchsnap_gadget_services::caps::OpenerCap::from_services(
            services,
            torchsnap_gadget_manifest::permissions::OpenerPermissionsDef {
                schemes: vec!["http".into(), "https".into()],
                open_path: false,
                reveal_path: false,
            },
        );
        *self.opener.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(opener));
    }

    /// The gadget started: read its views and build their lane. A second
    /// call keeps the running lane.
    pub fn start(&self) {
        let mut lane = self.lane.lock().unwrap_or_else(PoisonError::into_inner);
        if lane.is_some() {
            return;
        }
        *self
            .described
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Arc::from(self.ui.describe());
        *lane = Some(native_lane(
            Arc::clone(&self.ui),
            &self.gadget_id,
            self.console.clone(),
            self.sink
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
            self.opener
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
            Arc::clone(&self.session_ids),
            Arc::new(torchsnap_base::recurring::RuntimeTimers),
        ));
    }

    /// The app quits: every session ends at once, before any gadget is
    /// waited for. The lane stays for `stop`, which owes the views their
    /// `close`.
    pub fn begin_shutdown(&self) {
        if let Some(lane) = &*self.lane.lock().unwrap_or_else(PoisonError::into_inner) {
            lane.close_with(EndReason::Disabled);
            // Tasks stop with the sessions, not once a call that may still
            // run has returned.
            self.ui.abort_tasks();
        }
    }

    /// The gadget stops: the sessions end, and once no call of theirs runs
    /// any more, each view whose `open` returned hears its `close`. A call
    /// still running at `deadline` leaves the views without it, and
    /// `false` tells the caller that the call still runs on the gadget's
    /// code, so the gadget's own `disable` must not run beside it.
    pub fn stop(&self, deadline: Instant) -> bool {
        let Some(lane) = self
            .lane
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            return true;
        };
        *self
            .described
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Arc::from([]);
        lane.close_with(EndReason::Disabled);
        self.ui.abort_tasks();
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .min(IDLE_TIMEOUT);
        if !lane.wait_idle(wait) {
            torchsnap_base::record!(
                self.console,
                Warn,
                "gadget.disable";
                "A view of {} did not finish its call in time; its views were not closed",
                self.gadget_id
            );
            return false;
        }
        // A view whose close panics leaves the others to be closed.
        for session in lane.take_owed_closes() {
            let closed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                torchsnap_base::panics::recovering(|| self.ui.close(session));
            }));
            if let Err(payload) = closed {
                torchsnap_base::record!(
                    self.console,
                    Warn,
                    "gadget.disable";
                    "A view of {} panicked in its close: {}",
                    self.gadget_id,
                    torchsnap_base::panics::panic_message(payload.as_ref())
                );
            }
        }
        true
    }

    /// The views the running gadget described; none while it does not run.
    pub fn views(&self) -> Arc<[ViewInfo]> {
        Arc::clone(
            &self
                .described
                .read()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    pub fn sessions(&self) -> Option<Arc<dyn ViewSessions>> {
        self.lane
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .map(|lane| lane as Arc<dyn ViewSessions>)
    }
}

#[cfg(test)]
#[path = "native_ui_tests.rs"]
mod tests;
