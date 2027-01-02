// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The lane of a running guest instance
//
// `GadgetLane` queues and merges events and knows nothing of
// wasmtime. This module is its target over a real instance: it
// feeds the events to `gadget-events.update`, and sorts the
// effects of a call that nobody waits for. It also connects the
// instance's request table to the lane, so a finished request
// becomes a `Completed` event.
// =========================================================

use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::caps::ClipboardWatchCap;
use torchsnap_gadget_services::host_api::gadget_status::HostNotes;

use torchsnap_gadget_ui::{CallOrigin, Effect};

use crate::bindings::exports::torchsnap::gadget::gadget_events::GadgetUpdate;
use crate::bindings::outcome_of;
use crate::bindings::torchsnap::gadget::tree::Tree;
use torchsnap_base::console::{Level, Log, OpId, urls_without_secrets};

use super::dropped_effects::{NO_MEANING, by_kind, failures_of, record_dropped};
use super::runtime::WasmGadgetInstance;
use super::runtime::clock::Clock;
use super::runtime::instance::Traced;
use super::runtime::lane::{
    Called, Event, GadgetLane, LaneTarget, Queued, Timers, ViewDrops, call_stamp, timer_thread,
};
use super::runtime::requests::{Completion, RequestId, RequestOwner, RequestTable, request_thread};
use super::subscription_set::{ClipboardSource, Fire, SubscriptionSet};
use super::ui_tree::convert_view;
use crate::session_types::{
    HostView, SessionOutcome, SessionReply, TreeReply, UiQueued, session_thread,
};
use torchsnap_base::recurring::RecurringWork;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::host_api::views::{OpenView, SessionId};
use torchsnap_gadget_ui::wire::TreeJson;

pub(crate) type GuestLane = GadgetLane<GuestTarget>;

/// What the slot of a bridge does for the lane of its instance.
pub(crate) trait SlotLinks: Send + Sync {
    /// A call into `instance` failed in a way that poisoned its store.
    fn guest_failed(&self, instance: &Arc<WasmGadgetInstance>, error: &anyhow::Error);

    /// Effects of a call that the host honours. `stamp` is the user
    /// interaction behind the call, when one is still recent.
    fn honour(&self, stamp: Option<UserStamp>, effects: Vec<Effect>);
}

/// What a `gadget-events.update` answered, with the console operation of
/// its call. A caller that waited for the call reads the operation to
/// write what it makes of the effects under it.
pub(crate) struct GuestUpdate {
    pub(crate) update: GadgetUpdate,
    pub(crate) op: Option<OpId>,
}

/// What the target needs to take a view's tree: the gadget whose icons
/// it gates, the resolver of app icons, the intakes of its images and
/// markdown, and the opener of its links.
pub(crate) struct ViewTrees {
    pub(crate) gadget_id: GadgetId,
    pub(crate) app_icons: Option<torchsnap_gadget_services::images::icons::AppIconResolver>,
    /// Whether the views may draw favicons: the `website-metadata`
    /// permission.
    pub(crate) favicons: bool,
    /// Checks the image bytes of the views' calls and reads the package
    /// files their trees name.
    pub(crate) images: super::view_images::ImageIntake,
    /// Parses the markdown of the views' trees.
    pub(crate) markdown: super::view_markdown::MarkdownIntake,
    /// Opens the views' markdown links: the gadget's opener, which holds
    /// the schemes its manifest grants. `None` opens no link.
    pub(crate) opener: Option<Arc<torchsnap_gadget_services::caps::OpenerCap>>,
    /// The sessions shown on a settings page, whose trees are checked for
    /// what a page can hold.
    pub(crate) settings_sessions: std::sync::Mutex<std::collections::HashSet<SessionId>>,
}

impl ViewTrees {
    /// Views of `gadget_id` with no app icons, no favicons, no opener and fresh intakes.
    #[cfg(test)]
    pub(crate) fn new(gadget_id: GadgetId) -> Self {
        Self {
            gadget_id,
            app_icons: None,
            favicons: false,
            images: super::view_images::ImageIntake::default(),
            markdown: super::view_markdown::MarkdownIntake::default(),
            opener: None,
            settings_sessions: Default::default(),
        }
    }

    /// Notes where session `id` is shown, before its first tree arrives.
    pub(crate) fn begin(&self, id: SessionId, surface: torchsnap_gadget_ui::Surface) {
        if surface == torchsnap_gadget_ui::Surface::Settings {
            self.settings_sessions
                .lock()
                .expect("no code that holds the lock panics")
                .insert(id);
        }
    }

    /// The session has ended.
    pub(crate) fn end(&self, id: SessionId) {
        self.settings_sessions
            .lock()
            .expect("no code that holds the lock panics")
            .remove(&id);
    }

    /// The root the trees of session `id` are checked as.
    fn root_of(&self, id: SessionId) -> torchsnap_gadget_ui_host::Root {
        let settings = self
            .settings_sessions
            .lock()
            .expect("no code that holds the lock panics")
            .contains(&id);
        if settings {
            torchsnap_gadget_ui_host::Root::SettingsView
        } else {
            torchsnap_gadget_ui_host::Root::View
        }
    }
}

/// Where the gadget's subscriptions get their events from and send them to:
/// the timers that count the time, the clipboard watch, and the link of the
/// lane that an event is queued on.
pub(crate) struct SubscriptionSources {
    pub(crate) timers: Arc<dyn Timers>,
    pub(crate) link: Arc<LaneLink>,
    /// With the permission `clipboard-watch`: the gadget's end of the watch,
    /// and the notes of its slot.
    pub(crate) clipboard: Option<(Arc<ClipboardWatchCap>, HostNotes)>,
}

pub(crate) struct GuestTarget {
    instance: Arc<WasmGadgetInstance>,
    views: ViewTrees,
    table: Arc<RequestTable>,
    links: Weak<dyn SlotLinks>,
    clock: Arc<dyn Clock>,
    console: Log,
    /// What the gadget's subscriptions ask for: timers, whose fires become a
    /// `Tick` on the lane that the link points to, and the clipboard.
    subscriptions: SubscriptionSet,
    tick: Fire,
    /// Settles the copies whose events a call has delivered.
    clipboard: Option<Arc<ClipboardWatchCap>>,
}

impl GuestTarget {
    pub(crate) fn new(
        instance: Arc<WasmGadgetInstance>,
        table: Arc<RequestTable>,
        links: Weak<dyn SlotLinks>,
        clock: Arc<dyn Clock>,
        console: Log,
        sources: SubscriptionSources,
        views: ViewTrees,
    ) -> Self {
        let SubscriptionSources {
            timers,
            link,
            clipboard,
        } = sources;
        let cap = clipboard.as_ref().map(|(cap, _)| Arc::clone(cap));
        let source = clipboard.map(|(cap, notes)| {
            let link = Arc::clone(&link);
            ClipboardSource {
                cap,
                notes,
                changed: Arc::new(move |number| link.clipboard_changed(number)),
            }
        });
        let subscriptions =
            SubscriptionSet::new(RecurringWork::new(timers).owned_by(views.gadget_id.as_str()))
                .with_clipboard(source);
        Self {
            instance,
            views,
            table,
            links,
            clock,
            console,
            subscriptions,
            tick: Arc::new(move |key| link.tick(key)),
            clipboard: cap,
        }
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
        self.subscriptions.keys().len()
    }

    /// Ends what the gadget started: its timers stop and its requests are
    /// cancelled. The lane is closed separately.
    pub(crate) fn shutdown(&self) {
        self.subscriptions.stop_all();
        self.table.cancel_all();
    }

    /// Makes the subscriptions of an update the running timers. The list is
    /// complete, so every call that answers one replaces the last list.
    fn apply_subscriptions(&self, update: &GadgetUpdate, op: Option<OpId>) {
        let console = self.console.with_op(op);
        for warning in self.subscriptions.apply(&update.subscriptions, &self.tick) {
            console.write(Level::Warn, "gadget.lane", warning, Vec::new(), None);
        }
    }

    /// Nobody waits for a background call, so a failed one would vanish
    /// without a record. A direct event has a caller who reads the error.
    fn warn_background_failure(&self, events: &[Queued], op: Option<OpId>, message: &str) {
        let described: Vec<String> = events
            .iter()
            .filter_map(|queued| background_label(&queued.event))
            .collect();
        if described.is_empty() {
            return;
        }
        let described = described.join(", ");
        // The warning is one of the records of each request whose
        // completion the gadget could not take, and of each timer whose
        // tick it could not take.
        let console = events
            .iter()
            .filter_map(|queued| match &queued.event {
                Event::Completed(id) => Some(request_thread(*id)),
                Event::Tick(key) => Some(timer_thread(key)),
                _ => None,
            })
            .fold(self.console.with_op(op), |log, thread| {
                log.with_thread(thread)
            });
        let message = urls_without_secrets(message);
        torchsnap_base::record!(
            console,
            Warn,
            "gadget.lane",
            error = message.as_str();
            "Could not handle {described}: {message}"
        );
    }

    /// Reports a failed call to the slot when it poisoned the store, and
    /// turns it into the text a waiting caller gets. Of a failure of the
    /// guest that is the root cause alone, as the user reads it. The step
    /// and the backtrace are in the records of the call and of the crash.
    fn failure(&self, error: anyhow::Error) -> String {
        let Some(failed) = error
            .chain()
            .find_map(|link| link.downcast_ref::<crate::runtime::instance::GuestCallFailed>())
        else {
            return format!("{error:#}");
        };
        if let Some(links) = self.links.upgrade() {
            links.guest_failed(&self.instance, &error);
        }
        failed.root_cause().to_owned()
    }
}

impl GuestTarget {
    /// The user interaction a background call descends from, while it is
    /// recent, and with it the call's origin: a `dismiss` or a `fail` is then
    /// the answer to what the user just did.
    fn background_origin(&self, events: &[Queued]) -> (Option<UserStamp>, CallOrigin) {
        let stamp = call_stamp(events).filter(|stamp| stamp.is_alive(self.clock.now()));
        let origin = match stamp {
            Some(_) => CallOrigin::StampedTask,
            None => CallOrigin::Background,
        };
        (stamp, origin)
    }

    /// Hands the effects of `call` to the gadget's slot. A gadget torn down
    /// meanwhile has none, and then the record is all that is left of a
    /// message.
    fn hand_on(&self, console: &Log, call: &str, stamp: Option<UserStamp>, effects: Vec<Effect>) {
        const TORN_DOWN: &str = "the gadget was torn down before its effects were applied";
        if effects.is_empty() {
            return;
        }
        match self.links.upgrade() {
            Some(links) => links.honour(stamp, effects),
            None => {
                record_dropped(console, call, TORN_DOWN, &failures_of(&effects));
                self.debug(TORN_DOWN);
            }
        }
    }

    /// What a view call answered, as the lane takes it. A call that trapped
    /// has crashed the gadget by the time this returns, which ends its
    /// sessions; the text it leaves is not read.
    pub(crate) fn session_outcome(
        &self,
        id: SessionId,
        called: Traced<Result<crate::bindings::torchsnap::gadget::ui_types::ViewUpdate, String>>,
    ) -> SessionOutcome {
        let Traced { result, op } = called;
        let update = match result {
            Ok(Ok(update)) => update,
            Ok(Err(text)) => {
                return SessionOutcome {
                    reply: Err(text),
                    wake_gadget: false,
                    op,
                };
            }
            Err(error) => {
                return SessionOutcome {
                    reply: Err(self.failure(error)),
                    wake_gadget: false,
                    op,
                };
            }
        };
        let tree = match update.render {
            None => TreeReply::Same,
            Some(tree) => self.take_view(id, &TreeJson::from_json(tree)),
        };
        let sent = update
            .images
            .into_iter()
            .map(|image| (image.key, Arc::<[u8]>::from(image.bytes)))
            .collect();
        let images = take_images(&self.views, &self.console, id, sent, &tree);
        SessionOutcome {
            reply: Ok(SessionReply {
                tree,
                effects: outcome_of(update.effects, &self.console, op).effects,
                subscriptions: update
                    .subscriptions
                    .iter()
                    .map(crate::session_types::ViewSubscription::from)
                    .collect(),
                images,
                wake: update.wake.iter().copied().map(SessionId).collect(),
            }),
            wake_gadget: update.wake_gadget,
            op,
        }
    }

    fn take_view(&self, id: SessionId, tree: &TreeJson) -> TreeReply {
        take_view(&self.views, &self.console, id, tree)
    }
}

/// Check a view's tree as `views`' gadget sent it for session `id`, with
/// its markdown parsed through the session's intake, and write what the
/// check noticed to `console`: warnings and a refusal.
pub(crate) fn take_view(
    views: &ViewTrees,
    console: &Log,
    id: SessionId,
    tree: &TreeJson,
) -> TreeReply {
    let console = &console.with_thread(session_thread(id));
    // A link the gadget may not open stays text, so nothing offers it.
    let permits = |url: &str| {
        views
            .opener
            .as_ref()
            .is_some_and(|opener| opener.permits_url(url))
    };
    let mut markdown_warnings = Vec::new();
    let mut markdown = |nodes: &[(String, &str)]| {
        views
            .markdown
            .take_permitted(id, nodes, &permits, &mut markdown_warnings)
    };
    let converted = convert_view(
        tree,
        views.root_of(id),
        &crate::bindings::IconGrants {
            gadget: &views.gadget_id,
            launchables: None,
            app_icons: views.app_icons.as_ref().map(|resolver| {
                resolver as &dyn torchsnap_gadget_services::images::icons::ResolveAppIcon
            }),
            favicons: views.favicons,
        },
        &mut markdown,
    );
    for warning in markdown_warnings {
        console.write(Level::Warn, "gadget.ui", warning, Vec::new(), None);
    }
    for warning in converted.warnings {
        console.write(Level::Warn, "gadget.lane", warning, Vec::new(), None);
    }
    for record in converted.ui_records {
        console.write(Level::Warn, "gadget.ui", record, Vec::new(), None);
    }
    converted.tree
}

/// The images of a view call of session `id`, taken by `views`' intake:
/// the bytes the call sent, and the package files and stored blobs its
/// checked tree shows.
/// What the intake refused goes to `console`.
pub(crate) fn take_images(
    views: &ViewTrees,
    console: &Log,
    id: SessionId,
    sent: Vec<(String, Arc<[u8]>)>,
    tree: &TreeReply,
) -> super::view_images::TakenImages {
    let console = &console.with_thread(session_thread(id));
    let named = match tree {
        TreeReply::Valid(view) => Some(&view.images),
        TreeReply::Same | TreeReply::Refused(_) => None,
    };
    let mut warnings = Vec::new();
    let taken = views.images.take(id, sent, named, &mut warnings);
    for warning in warnings {
        console.write(Level::Warn, "gadget.ui", warning, Vec::new(), None);
    }
    taken
}

/// How long the system may take to open a view's link before the host
/// stops waiting for it. A first value; the open itself goes on.
const LINK_OPEN_TIMEOUT: Duration = Duration::from_secs(10);

/// Open a view's markdown link through `views`' opener, which checks the
/// schemes the gadget may open. The scheme is checked here, so a refused
/// link is refused at once; the open runs on the blocking pool, and its
/// failure goes to `console`.
pub(crate) fn open_view_link(
    views: &ViewTrees,
    console: &Log,
    link: &torchsnap_gadget_ui::link::ValidLink,
) -> Result<(), torchsnap_gadget_services::host_api::views::LinkRefused> {
    let opener = views
        .opener
        .as_ref()
        .filter(|opener| opener.permits_url(link.url()))
        .ok_or(torchsnap_gadget_services::host_api::views::LinkRefused::Denied)?;
    let opener = Arc::clone(opener);
    let console = console.clone();
    let url = link.url().to_owned();
    torchsnap_base::runtime::spawn_blocking(move || {
        let limit = torchsnap_gadget_services::host_api::host::OpenLimit {
            deadline: Some(std::time::Instant::now() + LINK_OPEN_TIMEOUT),
            cancel: None,
        };
        if let Err(error) = opener.open_url(&url, &limit) {
            use torchsnap_base::console::urls_without_secrets;
            let url = urls_without_secrets(&url);
            // The error can name the URL again.
            let reason = urls_without_secrets(&torchsnap_base::error::Chain(&error).to_string());
            torchsnap_base::record!(
                console,
                Warn,
                "gadget.ui",
                url = url,
                reason = reason;
                "Could not open a view's link {url}: {reason}"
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
        Event::Setting { key, .. } => Some(format!("setting \"{key}\"")),
        Event::Completed(_) => Some("completion of a request".to_owned()),
        Event::Tick(key) => Some(format!("timer \"{key}\"")),
        Event::ClipboardChanged(_) => Some("clipboard change".to_owned()),
    }
}

impl LaneTarget for GuestTarget {
    fn timer_owner(&self) -> String {
        self.views.gadget_id.as_str().to_owned()
    }

    type Update = GuestUpdate;
    type Stats = Tree;

    fn update(&self, events: &[Queued]) -> Called<GuestUpdate> {
        let Traced { result, op } = self.instance.update_traced(events);
        // The call was the gadget's chance at the copies whose events it got,
        // whether it answered, failed or trapped. A copy that arrived meanwhile
        // has a higher number and waits for its own event. A panic in the
        // host's code skips this: the copies then wait until the gadget is
        // turned off or the bound on waiting copies drops them.
        let delivered = events
            .iter()
            .filter_map(|queued| match queued.event {
                Event::ClipboardChanged(number) => Some(number),
                _ => None,
            })
            .max();
        if let Some((cap, through)) = self.clipboard.as_ref().zip(delivered) {
            cap.settle(through);
        }
        let result = match result {
            Ok(answer) => answer.map(|update| GuestUpdate { update, op }),
            Err(error) => Err(self.failure(error)),
        };
        Called { result, op }
    }

    fn stats(&self, item: &str) -> Result<Tree, String> {
        match self.instance.stats(item) {
            Ok(answer) => answer,
            Err(error) => Err(self.failure(error)),
        }
    }

    fn wants_wake(update: &GuestUpdate) -> bool {
        update.update.wake_gadget
    }

    fn woken(update: &GuestUpdate) -> Vec<SessionId> {
        update.update.wake.iter().copied().map(SessionId).collect()
    }

    fn after_close(&self) -> bool {
        self.instance.exports_gadget_events()
    }

    fn settle(&self, events: &[Queued], op: Option<OpId>, result: &Result<GuestUpdate, String>) {
        let console = self.console.with_op(op);
        let update = match result {
            Ok(guest) => &guest.update,
            Err(message) => {
                self.warn_background_failure(events, op, message);
                return;
            }
        };
        self.apply_subscriptions(update, op);
        // An action, a shortcut or a settings action runs alone and its
        // effects go back to the caller that waits for it, who knows the
        // entry point they came from.
        if let [only] = events
            && matches!(
                only.event,
                Event::Action(_) | Event::Shortcut(_) | Event::SettingsAction(_)
            )
        {
            return;
        }

        const CALL: &str = "a background call";
        let (stamp, origin) = self.background_origin(events);
        let (allowed, dropped): (Vec<_>, Vec<_>) =
            outcome_of(update.effects.clone(), &self.console, op)
                .effects
                .into_iter()
                .partition(|effect| effect.allowed_from(origin));
        record_dropped(&console, CALL, NO_MEANING, &dropped);
        self.hand_on(&console, CALL, stamp, allowed);
    }

    /// An action, shortcut or settings action whose caller stopped waiting
    /// answered after all. Its effects count as a background call's
    /// under the call's stamp: a footer line or a dismiss still reaches a
    /// launcher the user has not touched since, the gadget-wide effects
    /// apply, and what has no meaning without the caller goes. One record
    /// says what happened, since the caller already showed that the gadget
    /// was still working.
    fn settle_late(
        &self,
        events: &[Queued],
        op: Option<OpId>,
        result: Result<GuestUpdate, String>,
        took: Duration,
    ) {
        let console = self.console.with_op(op);
        let what = match events.first().map(|queued| &queued.event) {
            Some(Event::Action(_)) => "an action",
            Some(Event::Shortcut(_)) => "a shortcut",
            Some(Event::SettingsAction(_)) => "a settings action",
            _ => "a call",
        };
        let seconds = took.as_secs_f64();
        let update = match result {
            Ok(guest) => guest.update,
            Err(message) => {
                let message = urls_without_secrets(&message);
                torchsnap_base::record!(
                    console,
                    Warn,
                    "gadget.lane", seconds = seconds, reason = message.as_str();
                    "Could not finish {what} after {seconds:.1} s, when its caller had \
                     stopped waiting: {message}"
                );
                return;
            }
        };
        let (stamp, origin) = self.background_origin(events);
        let (allowed, dropped): (Vec<_>, Vec<_>) = outcome_of(update.effects, &self.console, op)
            .effects
            .into_iter()
            .partition(|effect| effect.allowed_from(origin));
        let said = match failures_of(&dropped).first() {
            Some(Effect::Fail(text)) => {
                format!("; the dropped message said: {}", urls_without_secrets(text))
            }
            _ => String::new(),
        };
        let applied: Vec<&str> = allowed.iter().map(Effect::name).collect();
        let dropped: Vec<&str> = by_kind(&dropped)
            .into_iter()
            .map(|(first, _)| first.name())
            .collect();
        let list = |names: &[&str]| {
            if names.is_empty() {
                "none".to_owned()
            } else {
                names.join(", ")
            }
        };
        torchsnap_base::record!(
            console,
            Warn,
            "gadget.lane", seconds = seconds, applied = list(&applied).to_string(), dropped = list(&dropped).to_string();
            "Finished {what} after {seconds:.1} s, when its caller had stopped waiting; \
             applied: {}; dropped: {}{said}",
            list(&applied),
            list(&dropped)
        );
        self.hand_on(&console, "a late answer", stamp, allowed);
    }

    fn deliver(&self, id: RequestId) -> bool {
        // The instance marks the outcome as handed over once it holds the
        // store, so the request is only looked at here.
        self.table.is_done(id)
    }

    fn open_session(&self, id: SessionId, request: &OpenView) -> SessionOutcome {
        self.views.begin(id, request.surface);
        self.session_outcome(id, self.instance.ui_open_traced(id, request))
    }

    fn update_session(
        &self,
        id: SessionId,
        events: &[UiQueued],
        host: &HostView,
    ) -> SessionOutcome {
        self.session_outcome(id, self.instance.ui_update_traced(id, events, host))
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
    ) -> Result<(), torchsnap_gadget_services::host_api::views::LinkRefused> {
        open_view_link(&self.views, &self.console, link)
    }

    fn close_session(&self, id: SessionId) {
        self.views.images.forget(id);
        self.views.markdown.forget(id);
        self.views.end(id);
        if let Err(error) = self
            .instance
            .ui_close(id, crate::runtime::limits::GuestExport::UiClose.class())
        {
            // A close has no caller to tell; a trap crashed the gadget.
            let _ = self.failure(error);
        }
    }

    fn view_effects_dropped(&self, session: SessionId, op: Option<OpId>, drops: &ViewDrops) {
        let console = self
            .console
            .with_op(op)
            .with_thread(session_thread(session));
        let ViewDrops { call, why, dropped } = drops;
        record_dropped(&console, &format!("a view's {call}"), why, dropped);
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

    fn told_no_view(&self, session: Option<SessionId>) {
        // A gadget may notify without an open view, which most notifies do.
        match session {
            None => torchsnap_base::record!(
                self.console,
                Trace,
                "gadget.lane";
                "Told no view: none of the gadget is open"
            ),
            Some(session) => torchsnap_base::record!(
                self.console.with_thread(session_thread(session)),
                Trace,
                "gadget.lane",
                session = session.0;
                "Told no view: the view the gadget notified is not open"
            ),
        }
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
        torchsnap_base::best_effort::discard(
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

    /// The user copied something: tell the gadget.
    pub(crate) fn clipboard_changed(&self, number: u64) {
        // A lane that closed ends the subscription, which settles the copy.
        if let Some(lane) = self.lane.get().and_then(Weak::upgrade) {
            lane.enqueue(Queued {
                event: Event::ClipboardChanged(number),
                stamp: None,
            });
        }
    }

    /// The gadget notified its views. Returns `false` while no lane is
    /// bound.
    pub(crate) fn notify(&self, session: Option<SessionId>, message: &str) -> bool {
        let Some(lane) = self.lane.get() else {
            return false;
        };
        if let Some(lane) = lane.upgrade() {
            lane.notify(session, message);
        }
        true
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
#[path = "guest_lane_tests.rs"]
mod tests;
