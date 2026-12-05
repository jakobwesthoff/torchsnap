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
use crate::wasm::bindings::exports::torchsnap::gadget::gadget_events::GadgetUpdate;
use crate::wasm::bindings::outcome_of;
use crate::wasm::bindings::torchsnap::gadget::tree::Tree;

use super::judge::judge_background;
use super::runtime::WasmGadgetInstance;
use super::runtime::clock::Clock;
use super::runtime::lane::{
    Event, GadgetLane, LaneTarget, Queued, TimerCancel, Timers, call_stamp,
};
use super::runtime::requests::{Completion, RequestId, RequestOwner, RequestTable};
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
    /// Checks the image bytes of the views' calls and reads the package
    /// files their trees name.
    pub(crate) images: super::view_images::ImageIntake,
    /// Parses the markdown of the views' trees.
    pub(crate) markdown: super::view_markdown::MarkdownIntake,
    /// Opens the views' markdown links: the gadget's opener, which holds
    /// the schemes its manifest grants. `None` opens no link.
    pub(crate) opener: Option<Arc<crate::caps::OpenerCap>>,
}

pub(crate) struct GuestTarget {
    instance: Arc<WasmGadgetInstance>,
    views: ViewTrees,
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

    /// What the target takes a view's tree with.
    pub(crate) fn views(&self) -> &ViewTrees {
        &self.views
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
        let tree = match &update.render {
            None => TreeReply::Same,
            Some(tree) => self.view_tree(&WireTree::from(tree.clone())),
        };
        let sent = update
            .images
            .into_iter()
            .map(|image| (image.key, Arc::<[u8]>::from(image.bytes)))
            .collect();
        let (images, named_images) = take_images(&self.views, &self.console, id, sent, &tree);
        let markdown = take_markdown(&self.views, &self.console, id, &tree);
        SessionOutcome {
            reply: Ok(SessionReply {
                tree,
                effects: outcome_of(update.effects, &self.console).effects,
                subscriptions: update
                    .subscriptions
                    .iter()
                    .map(crate::views::ViewSubscription::from)
                    .collect(),
                images,
                named_images,
                wake: update.wake.iter().copied().map(SessionId).collect(),
                markdown: markdown.documents,
                links: markdown.links,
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

/// The images of a view call of session `id`, taken by `views`' intake,
/// with what the call's valid tree names. What the intake refused goes to
/// `console`. Native views take the same path.
pub(crate) fn take_images(
    views: &ViewTrees,
    console: &Log,
    id: SessionId,
    sent: Vec<(String, Arc<[u8]>)>,
    tree: &TreeReply,
) -> (
    super::view_images::TakenImages,
    Option<super::view_images::NamedImages>,
) {
    let valid = match tree {
        TreeReply::Valid(view) => Some(&**view),
        TreeReply::Same | TreeReply::Refused(_) => None,
    };
    let mut warnings = Vec::new();
    let taken = views.images.take(id, sent, valid, &mut warnings);
    for warning in warnings {
        console.write(Level::Warn, "gadget.ui", warning, Vec::new(), None);
    }
    taken
}

/// The parsed markdown of a view call's valid tree; nothing for a call
/// without one. Native views take the same path.
pub(crate) fn take_markdown(
    views: &ViewTrees,
    console: &Log,
    id: SessionId,
    tree: &TreeReply,
) -> super::view_markdown::ParsedMarkdown {
    let TreeReply::Valid(view) = tree else {
        return super::view_markdown::ParsedMarkdown::default();
    };
    let mut warnings = Vec::new();
    // A link the gadget may not open stays text, so nothing offers it.
    let permits = |url: &str| {
        views
            .opener
            .as_ref()
            .is_some_and(|opener| opener.permits_url(url))
    };
    let parsed = views
        .markdown
        .take_permitted(id, view, &permits, &mut warnings);
    for warning in warnings {
        console.write(Level::Warn, "gadget.ui", warning, Vec::new(), None);
    }
    parsed
}

/// How long the system may take to open a view's link before the host
/// stops waiting for it. A first value; the open itself goes on.
const LINK_OPEN_WAIT: Duration = Duration::from_secs(10);

/// Open a view's markdown link through `views`' opener, which checks the
/// schemes the gadget may open. The scheme is checked here, so a refused
/// link is refused at once; the open runs on the blocking pool, and its
/// failure goes to `console`. Native views take the same path.
pub(crate) fn open_view_link(
    views: &ViewTrees,
    console: &Log,
    link: &torchsnap_gadget_ui::link::ValidLink,
) -> Result<(), crate::views::LinkRefused> {
    let opener = views
        .opener
        .as_ref()
        .filter(|opener| opener.permits_url(link.url()))
        .ok_or(crate::views::LinkRefused::NotPermitted)?;
    let opener = Arc::clone(opener);
    let console = console.clone();
    let url = link.url().to_owned();
    crate::runtime::spawn_blocking(move || {
        let limit = crate::host::OpenLimit {
            deadline: Some(std::time::Instant::now() + LINK_OPEN_WAIT),
            cancel: None,
        };
        if let Err(error) = opener.open_url(&url, &limit) {
            console.write(
                Level::Warn,
                "gadget.ui",
                format!(
                    "A view's link {url} did not open: {}",
                    crate::error::Chain(&error)
                ),
                Vec::new(),
                None,
            );
        }
    });
    Ok(())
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
    type Stats = Tree;

    fn update(&self, events: &[Queued]) -> Result<GadgetUpdate, String> {
        match self.instance.update(events) {
            Ok(answer) => answer,
            Err(error) => Err(self.failure(error)),
        }
    }

    fn stats(&self, item: &str) -> Result<Tree, String> {
        match self.instance.stats(item) {
            Ok(answer) => answer,
            Err(error) => Err(self.failure(error)),
        }
    }

    fn wants_wake(update: &GadgetUpdate) -> bool {
        update.wake_gadget
    }

    fn woken(update: &GadgetUpdate) -> Vec<SessionId> {
        update.wake.iter().copied().map(SessionId).collect()
    }

    fn after_close(&self) -> bool {
        self.instance.exports_gadget_events()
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

    /// An action, shortcut or settings action whose caller stopped waiting
    /// answered after all. Its effects are judged as a background call's
    /// under the call's stamp: a footer line or a dismiss still reaches a
    /// launcher the user has not touched since, the gadget-wide effects
    /// apply, and what has no meaning without the caller goes. One record
    /// says what happened, since the caller already showed that the gadget
    /// was still working.
    fn settle_late(&self, events: &[Queued], result: Result<GadgetUpdate, String>, took: Duration) {
        let what = match events.first().map(|queued| &queued.event) {
            Some(Event::Action(_)) => "An action",
            Some(Event::Shortcut(_)) => "A shortcut",
            Some(Event::SettingsAction(_)) => "A settings action",
            _ => "A call",
        };
        let seconds = took.as_secs_f64();
        let update = match result {
            Ok(update) => update,
            Err(message) => {
                crate::record!(
                    self.console,
                    Warn,
                    "gadget.lane";
                    "{what} answered with an error after {seconds:.1} s, \
                     when its caller had stopped waiting: {message}"
                );
                return;
            }
        };
        let stamp = call_stamp(events).filter(|stamp| stamp.is_alive(self.clock.now()));
        let effects = outcome_of(update.effects, &self.console).effects;
        let judged = judge_background(stamp.is_some(), effects);
        let applied: Vec<&str> = judged.honoured.iter().map(Effect::name).collect();
        let dropped: Vec<&str> = judged.dropped.iter().map(|(name, _)| *name).collect();
        let list = |names: &[&str]| {
            if names.is_empty() {
                "none".to_owned()
            } else {
                names.join(", ")
            }
        };
        crate::record!(
            self.console,
            Warn,
            "gadget.lane";
            "{what} answered after {seconds:.1} s, when its caller had stopped waiting; \
             applied: {}; dropped: {}",
            list(&applied),
            list(&dropped)
        );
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

    fn session_closed(&self, id: SessionId) {
        self.table.close_owner(id);
    }

    fn session_forgotten(&self, id: SessionId) {
        self.table.forget_owner(id);
    }

    fn drop_completion(&self, request: RequestId) {
        self.table.cancel(request);
    }

    fn honour_view_effects(&self, effects: Vec<Effect>) {
        // They are gadget-wide, so they carry no stamp.
        match self.links.upgrade() {
            Some(links) => links.honour(None, effects),
            None => self.debug("the gadget was torn down before its effects were applied"),
        }
    }

    fn open_link(
        &self,
        link: &torchsnap_gadget_ui::link::ValidLink,
    ) -> Result<(), crate::views::LinkRefused> {
        open_view_link(&self.views, &self.console, link)
    }

    fn close_session(&self, id: SessionId) {
        self.views.images.forget(id);
        self.views.markdown.forget(id);
        if let Err(error) = self.instance.ui_close(
            id,
            crate::wasm::runtime::limits::GuestExport::UiClose.class(),
        ) {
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
        let Some(lane) = self.lane.get().and_then(Weak::upgrade) else {
            return;
        };
        match completion.owner {
            RequestOwner::Gadget => lane.enqueue(Queued {
                event: Event::Completed(completion.id),
                stamp: completion.stamp,
            }),
            RequestOwner::Session(session) => {
                lane.session_completed(session, completion.id, completion.stamp);
            }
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

    // ----- markdown links ---------------------------------------------------

    use crate::caps::{OpenerCap, OpenerPermissions};
    use crate::views::LinkRefused;

    /// Views whose opener takes `schemes` and reports each opened URL.
    fn opening_views(schemes: &[&str]) -> (ViewTrees, std::sync::mpsc::Receiver<String>) {
        let (opened, receiver) = std::sync::mpsc::channel();
        let opened = std::sync::Mutex::new(opened);
        let opener = OpenerCap::from_closures(
            OpenerPermissions {
                schemes: schemes.iter().map(|scheme| (*scheme).to_owned()).collect(),
                open_path: false,
                reveal_path: false,
            },
            Box::new(move |url, _| {
                opened.lock().unwrap().send(url.to_owned()).unwrap();
                Ok(())
            }),
            Box::new(|_, _| Ok(())),
            Box::new(|_, _| Ok(())),
        );
        let views = ViewTrees {
            opener: Some(Arc::new(opener)),
            ..ViewTrees::default()
        };
        (views, receiver)
    }

    fn link(url: &str) -> torchsnap_gadget_ui::link::ValidLink {
        torchsnap_gadget_ui::link::parse(url).expect("a valid link")
    }

    #[test]
    fn a_link_opens_off_the_caller_s_thread_when_its_scheme_is_granted() {
        let (views, opened) = opening_views(&["https"]);
        open_view_link(
            &views,
            &crate::console::Collector::new(true).log(),
            &link("https://example.com"),
        )
        .expect("granted");
        assert_eq!(
            opened.recv_timeout(Duration::from_secs(10)).expect("opens"),
            "https://example.com"
        );
    }

    #[test]
    fn a_link_of_a_scheme_not_granted_or_without_an_opener_is_refused() {
        let (views, opened) = opening_views(&["https"]);
        assert_eq!(
            open_view_link(
                &views,
                &crate::console::Collector::new(true).log(),
                &link("http://example.com")
            ),
            Err(LinkRefused::NotPermitted)
        );
        assert_eq!(
            open_view_link(
                &ViewTrees::default(),
                &crate::console::Collector::new(true).log(),
                &link("https://example.com")
            ),
            Err(LinkRefused::NotPermitted),
            "a gadget without the opener permission opens no link"
        );
        assert!(opened.try_recv().is_err());
    }

    // ----- the warnings and records of a view's tree ---------------------------

    use crate::console::Collector;
    use crate::wasm::runtime::clock::FakeClock;
    use torchsnap_gadget_ui::{Icon, ui};

    fn encoded(node: ui::Node<()>) -> WireTree {
        node.encode_with(|()| Ok(String::new())).expect("encodes")
    }

    /// The level and text of the records written to `target`.
    fn written(collector: &Collector, target: &str) -> Vec<(Level, String)> {
        collector
            .records()
            .iter()
            .filter(|record| record.target == target)
            .map(|record| (record.level, record.message.clone()))
            .collect()
    }

    /// A list whose rows all carry the key `same`: the validator keeps the
    /// first and repairs the tree.
    fn tree_to_repair() -> WireTree {
        encoded(
            ui::list("Notes")
                .items(&["a", "b"], |_| "same", |text| ui::item("same", *text))
                .into(),
        )
    }

    #[test]
    fn an_icon_the_gate_refuses_is_a_warning_of_the_lane_and_the_tree_stays_valid() {
        let collector = Collector::new(true);
        let tree = encoded(ui::icon(Icon::AppIcon("com.example.app".into())).into());

        let reply = view_tree(
            &ViewTrees::default(),
            &*FakeClock::new(),
            &collector.log(),
            &tree,
        );

        assert!(matches!(reply, TreeReply::Valid(_)));
        let warned = written(&collector, "gadget.lane");
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert_eq!(warned[0].0, Level::Warn);
        assert!(
            warned[0].1.contains("com.example.app") && warned[0].1.contains("app-icons"),
            "{}",
            warned[0].1
        );
    }

    #[test]
    fn a_repair_record_is_written_once_per_window_of_the_gadgets_limiter() {
        let collector = Collector::new(true);
        let clock = FakeClock::new();
        let views = ViewTrees::default();
        let repair = |expected: usize, why: &str| {
            let reply = view_tree(&views, &*clock, &collector.log(), &tree_to_repair());
            assert!(matches!(reply, TreeReply::Valid(_)), "{why}");
            let records = written(&collector, "gadget.ui");
            assert_eq!(records.len(), expected, "{why}: {records:?}");
        };

        repair(1, "the first repair is written");
        repair(1, "a second inside the window is held back");
        clock.advance(Duration::from_millis(999));
        repair(1, "a moment short of the window is held back");
        clock.advance(Duration::from_millis(1));
        repair(2, "the next window writes again");

        let records = written(&collector, "gadget.ui");
        assert!(
            records.iter().all(|(level, text)| *level == Level::Warn
                && text.starts_with(crate::wasm::ui_tree::REPAIR_RECORD_PREFIX)),
            "{records:?}"
        );
    }

    #[test]
    fn a_tree_the_validator_refuses_is_written_every_time() {
        let collector = Collector::new(true);
        let clock = FakeClock::new();
        let views = ViewTrees::default();
        let refused = WireTree {
            nodes: Vec::new(),
            props: Vec::new(),
        };

        for _ in 0..2 {
            let reply = view_tree(&views, &*clock, &collector.log(), &refused);
            assert!(matches!(reply, TreeReply::Refused(_)));
        }

        let records = written(&collector, "gadget.ui");
        assert_eq!(records.len(), 2, "{records:?}");
        assert!(records.iter().all(|(_, text)| text.starts_with("refused")));
    }

    #[test]
    fn links_past_the_trees_cap_are_a_warning_and_keep_their_text() {
        let (views, _opened) = opening_views(&["https"]);
        let collector = Collector::new(true);
        let cap = torchsnap_gadget_ui::model::Caps::HOST.markdown_links();
        let source: String = (0..=cap)
            .map(|n| format!("[link {n}](https://example.com/{n}) "))
            .collect();
        let tree = encoded(ui::markdown(source).into());
        let reply = view_tree(&views, &*FakeClock::new(), &collector.log(), &tree);

        let parsed = take_markdown(&views, &collector.log(), SessionId(1), &reply);

        assert_eq!(parsed.links.len(), cap, "the cap keeps its links");
        let warned = written(&collector, "gadget.ui");
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert_eq!(warned[0].0, Level::Warn);
        assert!(
            warned[0].1.contains(&format!("more than {cap} links")),
            "{}",
            warned[0].1
        );
    }
}
