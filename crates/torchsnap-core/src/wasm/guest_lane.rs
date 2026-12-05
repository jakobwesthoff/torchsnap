// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The lane of a running guest instance
//
// `GadgetLane` queues and merges events and knows nothing of
// wasmtime. This module is its target over a real instance: it
// feeds the events to `gadget-events.update`, and judges what a
// call that nobody waits for answers. It also connects the
// instance's request table to the lane, so a finished request
// becomes a `Completed` event.
// =========================================================

use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use torchsnap_gadget_ui::Effect;

use crate::console::{Level, Log};
use crate::wasm::bindings::exports::torchsnap::gadget::gadget_events::{GadgetUpdate, StatRow};
use crate::wasm::bindings::outcome_of;

use super::judge::judge_background;
use super::runtime::WasmGadgetInstance;
use super::runtime::clock::Clock;
use super::runtime::lane::{
    Event, GadgetLane, LaneTarget, Queued, TimerCancel, Timers, call_stamp,
};
use super::runtime::requests::{Completion, RequestId, RequestTable};
use super::timer_set::{Fire, TimerSet};
use super::ui_tree::{UiRecordLimiter, convert_view};
use crate::gadgets::UserStamp;
use crate::views::{
    HostView, OpenView, SessionId, SessionOutcome, SessionReply, TreeReply, UiQueued,
};
use torchsnap_gadget_ui::wire::WireTree;

pub(crate) type GuestLane = GadgetLane<GuestTarget>;

/// What the slot of a bridge does for the lane of its instance.
pub(crate) trait SlotLinks: Send + Sync {
    /// A call into `instance` failed in a way that poisoned its store.
    fn guest_failed(&self, instance: &Arc<WasmGadgetInstance>, error: &anyhow::Error);

    /// Effects of a background call that the host honours. `stamp` is the
    /// user interaction behind the call, when one is still recent.
    fn honour(&self, stamp: Option<UserStamp>, effects: Vec<Effect>);
}

/// What the target needs to take a view's tree: the gadget whose icons
/// it gates, the resolver of app icons, and the limit on repair records,
/// shared with the gadget's searches.
#[derive(Default)]
pub(crate) struct ViewTrees {
    pub(crate) gadget_id: String,
    pub(crate) app_icons: Option<crate::icons::AppIconResolver>,
    pub(crate) repairs: Arc<std::sync::Mutex<UiRecordLimiter>>,
}

pub(crate) struct GuestTarget {
    instance: Arc<WasmGadgetInstance>,
    views: ViewTrees,
    /// The sessions whose ignored images were reported once already.
    images_reported: std::sync::Mutex<std::collections::HashSet<SessionId>>,
    table: Arc<RequestTable>,
    links: Weak<dyn SlotLinks>,
    clock: Arc<dyn Clock>,
    console: Log,
    /// The timers the gadget's subscriptions ask for. A fire becomes a
    /// `Tick` on the lane that the link points to.
    timers: TimerSet,
    tick: Fire,
}

impl GuestTarget {
    pub(crate) fn new(
        instance: Arc<WasmGadgetInstance>,
        table: Arc<RequestTable>,
        links: Weak<dyn SlotLinks>,
        clock: Arc<dyn Clock>,
        console: Log,
        timers: Arc<dyn Timers>,
        link: Arc<LaneLink>,
    ) -> Self {
        Self {
            instance,
            views: ViewTrees::default(),
            images_reported: std::sync::Mutex::default(),
            table,
            links,
            clock,
            console,
            timers: TimerSet::new(timers),
            tick: Arc::new(move |key| link.tick(key)),
        }
    }

    /// The same target, taking its views' trees for `views`' gadget.
    pub(crate) fn with_views(mut self, views: ViewTrees) -> Self {
        self.views = views;
        self
    }

    #[cfg(test)]
    pub(crate) fn open_requests(&self) -> usize {
        self.table.open_requests()
    }

    /// How many timers run.
    #[cfg(test)]
    pub(crate) fn running_timers(&self) -> usize {
        self.timers.keys().len()
    }

    /// Ends what the gadget started: its timers stop and its requests are
    /// cancelled. The lane is closed separately.
    pub(crate) fn shutdown(&self) {
        self.timers.stop_all();
        self.table.cancel_all();
    }

    /// Makes the subscriptions of an update the running timers. The list is
    /// complete, so every call that answers one replaces the last list.
    fn apply_subscriptions(&self, update: &GadgetUpdate) {
        for warning in self.timers.apply(&update.subscriptions, &self.tick) {
            self.warn(&warning);
        }
    }

    /// Nobody waits for a background call, so a failed one would vanish
    /// without a record. A direct event has a caller who reads the error,
    /// and a scheduled task has its own record.
    fn warn_background_failure(&self, events: &[Queued], message: &str) {
        let described: Vec<String> = events
            .iter()
            .filter_map(|queued| background_label(&queued.event))
            .collect();
        if described.is_empty() {
            return;
        }
        let name = self.instance.gadget_name();
        let described = described.join(", ");
        crate::record!(
            self.console,
            Warn,
            "gadget.lane",
            error = message;
            "{name} could not take its event ({described}): {message}"
        );
    }

    /// Reports a failed call to the slot when it poisoned the store, and
    /// turns it into the text a waiting caller gets. A failure of the guest
    /// keeps its one line: the chain below it holds the backtrace, which
    /// belongs in the log.
    fn failure(&self, error: anyhow::Error) -> String {
        if crate::wasm::runtime::instance::is_guest_call_failure(&error) {
            if let Some(links) = self.links.upgrade() {
                links.guest_failed(&self.instance, &error);
            }
            return error.to_string();
        }
        format!("{error:#}")
    }
}

impl GuestTarget {
    /// What a view call answered, as the lane takes it. A call that trapped
    /// has crashed the gadget by the time this returns, which ends its
    /// sessions; the text it leaves is not read.
    fn session_outcome(
        &self,
        id: SessionId,
        result: anyhow::Result<
            Result<crate::wasm::bindings::torchsnap::gadget::ui_types::ViewUpdate, String>,
        >,
    ) -> SessionOutcome {
        let update = match result {
            Ok(Ok(update)) => update,
            Ok(Err(text)) => {
                return SessionOutcome {
                    reply: Err(text),
                    wake_gadget: false,
                };
            }
            Err(error) => {
                return SessionOutcome {
                    reply: Err(self.failure(error)),
                    wake_gadget: false,
                };
            }
        };
        for (level, line) in ignored_parts(
            &mut self
                .images_reported
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            id,
            update.images.len(),
            update.wake.len(),
        ) {
            self.console
                .write(level, "gadget.ui", line, Vec::new(), None);
        }
        let tree = match &update.render {
            None => TreeReply::Same,
            Some(tree) => self.view_tree(&WireTree::from(tree.clone())),
        };
        SessionOutcome {
            reply: Ok(SessionReply {
                tree,
                effects: outcome_of(update.effects, &self.console).effects,
                subscriptions: update
                    .subscriptions
                    .iter()
                    .map(crate::views::ViewSubscription::from)
                    .collect(),
            }),
            wake_gadget: update.wake_gadget,
        }
    }

    fn view_tree(&self, tree: &WireTree) -> TreeReply {
        view_tree(&self.views, &*self.clock, &self.console, tree)
    }
}

/// Validate a view's tree as `views`' gadget sent it, and write what the
/// validator noticed to `console`: warnings, and repair records within
/// the gadget's limit. Native views take the same path.
pub(crate) fn view_tree(
    views: &ViewTrees,
    clock: &dyn Clock,
    console: &Log,
    tree: &WireTree,
) -> TreeReply {
    let converted = convert_view(
        tree,
        &views.gadget_id,
        views
            .app_icons
            .as_ref()
            .map(|resolver| resolver as &dyn super::bindings::ResolveAppIcon),
    );
    for warning in converted.warnings {
        console.write(Level::Warn, "gadget.lane", warning, Vec::new(), None);
    }
    for record in converted.ui_records {
        let is_repair = record.starts_with(super::ui_tree::REPAIR_RECORD_PREFIX);
        if is_repair
            && !views
                .repairs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .allow(clock.now())
        {
            continue;
        }
        console.write(Level::Warn, "gadget.ui", record, Vec::new(), None);
    }
    converted.tree
}

/// What a view update carries that this host does not take yet: images,
/// which arrive with a later step, reported once per session, and the
/// sessions whose tasks woke, which no session has yet.
/// The session `id` closed: the image warning forgets it.
fn session_closed(reported: &mut std::collections::HashSet<SessionId>, id: SessionId) {
    reported.remove(&id);
}

fn ignored_parts(
    reported: &mut std::collections::HashSet<SessionId>,
    id: SessionId,
    images: usize,
    wake: usize,
) -> Vec<(Level, String)> {
    let mut lines = Vec::new();
    if images > 0 && reported.insert(id) {
        lines.push((
            Level::Warn,
            format!("ignored {images} images of a view: images arrive with a later step"),
        ));
    }
    if wake > 0 {
        lines.push((
            Level::Debug,
            format!("ignored the wake of {wake} sessions: sessions run no tasks yet"),
        ));
    }
    lines
}

/// How a warning names an event nobody waits for, `None` for the events
/// whose caller reads the error or that report on their own.
fn background_label(event: &Event) -> Option<String> {
    match event {
        Event::Action(_) | Event::SettingsAction(_) | Event::Shortcut(_) => None,
        Event::Scheduled(_) => None,
        Event::Setting { key, .. } => Some(format!("setting \"{key}\"")),
        Event::Completed(id) => Some(format!("request {id:?}")),
        Event::Tick(key) => Some(format!("timer \"{key}\"")),
    }
}

impl LaneTarget for GuestTarget {
    type Update = GadgetUpdate;
    type Stats = Vec<StatRow>;

    fn update(&self, events: &[Queued]) -> Result<GadgetUpdate, String> {
        match self.instance.update(events) {
            Ok(answer) => answer,
            Err(error) => Err(self.failure(error)),
        }
    }

    fn stats(&self, item: &str) -> Result<Vec<StatRow>, String> {
        match self.instance.stats(item) {
            Ok(answer) => answer,
            Err(error) => Err(self.failure(error)),
        }
    }

    fn wants_wake(update: &GadgetUpdate) -> bool {
        update.wake_gadget
    }

    fn settle(&self, events: &[Queued], result: &Result<GadgetUpdate, String>) {
        // A task has no caller to tell, so the console is where its outcome
        // shows. A task that returns an error does not turn the gadget off;
        // a crash does, and the slot has written that record.
        if let [
            Queued {
                event: Event::Scheduled(task),
                ..
            },
        ] = events
        {
            let name = self.instance.gadget_name();
            match result {
                Ok(_) => crate::record!(
                    self.console,
                    Info,
                    "gadget.task",
                    task = task.as_str();
                    "{name} ran task \"{task}\""
                ),
                Err(message) => crate::record!(
                    self.console,
                    Error,
                    "gadget.task",
                    task = task.as_str(),
                    error = message.as_str();
                    "{name} task \"{task}\" failed"
                ),
            }
        }
        let update = match result {
            Ok(update) => update,
            Err(message) => {
                self.warn_background_failure(events, message);
                return;
            }
        };
        self.apply_subscriptions(update);
        // An action, a shortcut or a settings action runs alone and its
        // effects go back to the caller that waits for it, who judges them
        // as the entry point they came from.
        if let [only] = events
            && matches!(
                only.event,
                Event::Action(_) | Event::Shortcut(_) | Event::SettingsAction(_)
            )
        {
            return;
        }

        let stamp = call_stamp(events).filter(|stamp| stamp.is_alive(self.clock.now()));
        let effects = outcome_of(update.effects.clone(), &self.console).effects;
        let judged = judge_background(stamp.is_some(), effects);
        for (name, count) in &judged.dropped {
            crate::record!(
                self.console,
                Warn,
                "gadget.effect",
                effect = *name,
                count = *count as u64;
                "Dropped {count} {name} effect(s) of a background call: they have no meaning there"
            );
        }
        if judged.honoured.is_empty() {
            return;
        }
        match self.links.upgrade() {
            Some(links) => links.honour(stamp, judged.honoured),
            None => self.debug("the gadget was torn down before its effects were applied"),
        }
    }

    fn deliver(&self, id: RequestId) -> bool {
        // The instance marks the outcome as handed over once it holds the
        // store, so the request is only looked at here.
        self.table.is_done(id)
    }

    fn end_call(&self) {}

    fn open_session(&self, id: SessionId, request: &OpenView) -> SessionOutcome {
        self.session_outcome(id, self.instance.ui_open(id, request))
    }

    fn update_session(
        &self,
        id: SessionId,
        events: &[UiQueued],
        host: &HostView,
    ) -> SessionOutcome {
        self.session_outcome(id, self.instance.ui_update(id, events, host))
    }

    fn honour_view_effects(&self, effects: Vec<Effect>) {
        // They are gadget-wide, so they carry no stamp.
        match self.links.upgrade() {
            Some(links) => links.honour(None, effects),
            None => self.debug("the gadget was torn down before its effects were applied"),
        }
    }

    fn close_session(&self, id: SessionId) {
        session_closed(
            &mut self
                .images_reported
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            id,
        );
        if let Err(error) = self.instance.ui_close(id) {
            // A close has no caller to tell; a trap crashed the gadget.
            let _ = self.failure(error);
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

/// Runs a closure after a delay on the host's runtime.
pub(crate) struct RuntimeTimers;

impl Timers for RuntimeTimers {
    fn after(&self, delay: Duration, job: Box<dyn FnOnce() + Send>) -> TimerCancel {
        let task = crate::runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            job();
        });
        let abort = task.abort_handle();
        TimerCancel::new(move || abort.abort())
    }
}

/// The way from a request table to the lane of the same instance. The
/// table is built first, so the lane is bound afterwards; the table
/// holds the link and the link holds the lane only weakly, which keeps
/// instance, table and lane from keeping each other alive.
#[derive(Default)]
pub(crate) struct LaneLink {
    lane: OnceLock<Weak<GuestLane>>,
}

impl LaneLink {
    pub(crate) fn bind(&self, lane: &Arc<GuestLane>) {
        crate::best_effort::discard(
            self.lane.set(Arc::downgrade(lane)),
            "a link is bound once, right after its lane is built",
        );
    }

    /// A timer fired: tell the gadget. `false` when the lane is gone or
    /// closed, which ends the timer.
    pub(crate) fn tick(&self, key: &str) -> bool {
        let Some(lane) = self.lane.get().and_then(Weak::upgrade) else {
            return false;
        };
        if lane.is_closed() {
            return false;
        }
        lane.enqueue(Queued {
            event: Event::Tick(key.to_owned()),
            stamp: None,
        });
        true
    }

    /// The gadget notified its views.
    pub(crate) fn notify(&self, session: Option<SessionId>, message: &str) {
        if let Some(lane) = self.lane.get().and_then(Weak::upgrade) {
            lane.notify(session, message);
        }
    }

    /// A request finished: tell the gadget, with the stamp it carries.
    pub(crate) fn completed(&self, completion: Completion) {
        if let Some(lane) = self.lane.get().and_then(Weak::upgrade) {
            lane.enqueue(Queued {
                event: Event::Completed(completion.id),
                stamp: completion.stamp,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_names_each_background_event_by_its_kind_and_identity() {
        let label = |event| background_label(&event);

        assert_eq!(
            label(Event::Setting {
                key: "theme".into(),
                value: "\"dark\"".into()
            }),
            Some("setting \"theme\"".to_owned())
        );
        assert_eq!(label(Event::Completed(7)), Some("request 7".to_owned()));
        assert_eq!(
            label(Event::Tick("fast".into())),
            Some("timer \"fast\"".to_owned())
        );
    }

    #[test]
    fn an_event_with_a_caller_or_its_own_record_has_no_label() {
        for event in [
            Event::Action("do".into()),
            Event::SettingsAction("item".into()),
            Event::Shortcut("id".into()),
            Event::Scheduled("task".into()),
        ] {
            assert_eq!(background_label(&event), None, "{event:?}");
        }
    }

    #[test]
    fn images_of_a_view_are_ignored_with_one_warning_per_session() {
        let mut reported = std::collections::HashSet::new();
        let first = ignored_parts(&mut reported, SessionId(1), 2, 0);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].0, Level::Warn);
        assert!(first[0].1.contains("ignored 2 images"), "{}", first[0].1);
        assert!(ignored_parts(&mut reported, SessionId(1), 1, 0).is_empty());
        assert_eq!(ignored_parts(&mut reported, SessionId(2), 1, 0).len(), 1);
        assert!(ignored_parts(&mut reported, SessionId(3), 0, 0).is_empty());
    }

    #[test]
    fn a_closed_session_is_forgotten_by_the_image_warning() {
        let mut reported = std::collections::HashSet::new();
        ignored_parts(&mut reported, SessionId(1), 2, 0);
        session_closed(&mut reported, SessionId(1));
        assert!(reported.is_empty());
    }

    #[test]
    fn woken_sessions_are_ignored_with_a_debug_record() {
        let mut reported = std::collections::HashSet::new();
        let lines = ignored_parts(&mut reported, SessionId(1), 0, 3);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].0, Level::Debug);
    }
}
