// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The view sessions of a lane
//
// Beside the gadget-scope queue the lane keeps one entry per open view.
// An entry walks through its phases: its open waits, runs, and leaves the
// session open; events queue for it and coalesce; a close is either
// nothing (the open never ran), a close call after the open (the open
// ran meanwhile), or a close call in turn. The guest calls themselves run
// on the lane's drain, outside the lock; what a finished call becomes
// is decided here, under the lock, so a session that closed meanwhile
// never sees its result published.
// =========================================================

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use torchsnap_gadget_ui::Effect;
use torchsnap_gadget_ui::Slot as ActionSlot;
use torchsnap_gadget_ui::limits::LIVE_IMAGE_BYTES;
use torchsnap_gadget_ui::link::ValidLink;
use torchsnap_gadget_ui::model::ValidView;

use crate::commands::types::EntryIcon;
use crate::gadget_notes::{GadgetNotes, NOTE_WINDOW};

use super::Timers;
use crate::gadgets::UserStamp;
use crate::views::{
    Activated, CallKind, CollectionWindow, EndReason, HostView, LinkRefused, MAX_SESSIONS,
    MOST_WOKEN, OpenRefused, OpenView, QueuedEvent, SessionId, SessionOutcome, StoreKey, TreeReply,
    UiEvent, UiQueued, UpdateEntry, ViewImages, ViewMarkdown, ViewMessage, ViewSink,
    judge_view_effects,
};
use crate::wasm::timer_set::{Fire, TimerSet};

/// The most `notify` messages a session holds before its view took them.
pub(crate) const MAX_UNDELIVERED: usize = 64;

/// Where a session is in its life.
#[derive(Debug)]
enum Phase {
    /// The open waits for its turn.
    Opening(OpenView),
    /// The open runs on the drain.
    Running {
        entry: UpdateEntry,
    },
    Open,
    /// The launcher closed the session; the view's close call waits.
    Closing,
    /// The launcher closed the session while its open ran. An open that
    /// returns `Ok` is closed next; one that fails leaves nothing.
    ClosedWhileRunning,
    /// The view's close call runs on the drain.
    CloseRunning,
    /// The lane closed while the session's open ran. An open that returns
    /// `Ok` owes the view a close, which the host makes once the instance
    /// is idle.
    Orphaned,
}

/// What an action of a tree runs.
#[derive(Debug, Clone)]
struct TableAction {
    command: String,
    /// The item it belongs to; `None` for the inline and the empty state.
    item_key: Option<String>,
}

/// The actions of one tree version, by the path of their stop, each with
/// its slot, and the links of its markdown by their path. A link is no
/// command of the gadget, so the two never answer each other's lookup.
#[derive(Debug, Default)]
struct ActionTable {
    actions: HashMap<String, Vec<(ActionSlot, TableAction)>>,
    links: HashMap<String, ValidLink>,
}

impl ActionTable {
    fn of(view: &ValidView<EntryIcon>) -> Self {
        let mut actions: HashMap<String, Vec<(ActionSlot, TableAction)>> = HashMap::new();
        let mut add =
            |path: &str, item_key: Option<&str>, stop: &torchsnap_gadget_ui::Actions<String>| {
                for (slot, action) in stop.iter() {
                    actions.entry(path.to_owned()).or_default().push((
                        slot,
                        TableAction {
                            command: action.command.clone(),
                            item_key: item_key.map(str::to_owned),
                        },
                    ));
                }
            };
        if let Some(inline) = view.inline() {
            add(inline.path(), None, inline.actions());
        }
        if let Some(collection) = view.collection() {
            for item in collection.items().iter().filter_map(|slot| slot.item()) {
                add(item.path(), Some(item.key()), item.actions());
            }
            if let Some(action) = collection.empty().and_then(|empty| empty.action()) {
                actions.entry(collection.empty_path()).or_default().push((
                    ActionSlot::Primary,
                    TableAction {
                        command: action.command.clone(),
                        item_key: None,
                    },
                ));
            }
        }
        Self {
            actions,
            links: HashMap::new(),
        }
    }
}

/// The most tree versions a session keeps the actions of.
const MAX_TABLES: usize = 8;

/// The action tables of the trees the launcher may still activate: the one
/// it painted last and the ones that arrived after it.
#[derive(Debug, Default)]
struct ActionTables {
    versions: VecDeque<(u64, ActionTable)>,
    painted: u64,
}

impl ActionTables {
    /// Keep the table of a new version. Over the cap, the painted table
    /// and the newest stay; the oldest unpainted one between them goes.
    fn push(&mut self, version: u64, table: ActionTable) {
        self.versions.push_back((version, table));
        if self.versions.len() > MAX_TABLES {
            let painted = self.painted;
            let oldest_unpainted = self
                .versions
                .iter()
                .position(|(held, _)| *held != painted)
                .expect("over the cap, more than the painted version is held");
            self.versions.remove(oldest_unpainted);
        }
    }

    /// The launcher painted `version`: the older ones go.
    fn painted(&mut self, version: u64) {
        self.painted = version;
        self.versions.retain(|(held, _)| *held >= version);
    }

    fn find_link(&self, version: u64, path: &str) -> Option<&ValidLink> {
        let (_, table) = self.versions.iter().find(|(held, _)| *held == version)?;
        table.links.get(path)
    }

    fn find(&self, version: u64, path: &str, slot: ActionSlot) -> Option<&TableAction> {
        let (_, table) = self.versions.iter().find(|(held, _)| *held == version)?;
        table
            .actions
            .get(path)?
            .iter()
            .find(|(held, _)| *held == slot)
            .map(|(_, action)| action)
    }
}

/// What the view of a session listens to.
#[derive(Default)]
struct Subscribed {
    /// Made with the session's first list.
    timers: Option<TimerSet>,
    selection: bool,
    settings: BTreeSet<String>,
}

struct Slot {
    phase: Phase,
    /// The view the session shows.
    view: String,
    tables: ActionTables,
    subscribed: Subscribed,
    /// `notify` messages that wait for the hold after a UI call to pass.
    held: Vec<String>,
    pending: Vec<UiQueued>,
    sink: ViewSink,
    next_seq: u64,
    /// Grows with every valid tree.
    version: u64,
    /// The host refused the last tree, so the next call asks for it again.
    resend: bool,
    window: WindowState,
    images: ImageStore,
    /// The parsed markdown of the newest valid tree.
    markdown: ViewMarkdown,
    /// The lane told its target that the session ended.
    marked_closed: bool,
    /// Another owner woke the session's tasks: its next call has no event.
    woken: bool,
    /// A timer will set `woken`.
    wake_timed: bool,
    /// A task of a native view panicked while the session's open ran.
    task_panicked: bool,
    /// How many calls in a row named the session itself in their `wake`.
    own_wake_run: u32,
}

/// The image bytes a session holds for the trees the launcher may still
/// show: the one it painted last and the ones after it. Every entry counts
/// against the live budget, and an entry leaves only once the launcher
/// painted a tree newer than the last one that named it, so the bytes in
/// all published snapshots together stay within the budget.
#[derive(Debug, Default)]
struct ImageStore {
    entries: HashMap<StoreKey, StoredImage>,
    /// What the newest valid tree names.
    named: HashSet<StoreKey>,
    /// Bytes keys the newest tree names whose bytes reached the host and
    /// did not fit, with their length.
    missing: BTreeMap<String, usize>,
    /// The newest version the launcher painted.
    painted: u64,
}

#[derive(Debug)]
struct StoredImage {
    bytes: Arc<[u8]>,
    /// The newest version whose tree names the key.
    last_named: u64,
}

impl ImageStore {
    fn live(&self) -> usize {
        self.entries.values().map(|entry| entry.bytes.len()).sum()
    }

    /// Tree `version` names `named`: its keys stay, and a missing key it no
    /// longer names is forgotten.
    fn name(&mut self, named: HashSet<StoreKey>, version: u64) {
        for (key, entry) in &mut self.entries {
            if named.contains(key) {
                entry.last_named = version;
            }
        }
        self.missing
            .retain(|key, _| named.contains(&StoreKey::Bytes(key.clone())));
        self.named = named;
    }

    /// Keep the bytes the newest tree names while they fit the budget. A
    /// key held already keeps its bytes. A bytes key that does not fit
    /// becomes missing; a package file that does not fit shows the
    /// placeholder until a later call has room.
    fn admit(&mut self, images: Vec<(StoreKey, Arc<[u8]>)>, version: u64) {
        let budget = LIVE_IMAGE_BYTES as usize;
        for (key, bytes) in images {
            if !self.named.contains(&key) {
                continue;
            }
            if let Some(entry) = self.entries.get_mut(&key) {
                entry.last_named = entry.last_named.max(version);
                continue;
            }
            if self.live() + bytes.len() > budget {
                if let StoreKey::Bytes(key) = key {
                    self.missing.insert(key, bytes.len());
                }
                continue;
            }
            if let StoreKey::Bytes(key) = &key {
                self.missing.remove(key);
            }
            self.entries.insert(
                key,
                StoredImage {
                    bytes,
                    last_named: version,
                },
            );
        }
    }

    /// The launcher painted `version`: bytes only older trees named go.
    fn painted(&mut self, version: u64) {
        self.painted = version;
        self.entries.retain(|_, entry| entry.last_named >= version);
    }

    /// The missing keys to list to the view: once the launcher painted the
    /// newest tree, each key that fits the room left now.
    fn ready(&self, newest: u64) -> Vec<String> {
        if self.painted < newest {
            return Vec::new();
        }
        let room = (LIVE_IMAGE_BYTES as usize).saturating_sub(self.live());
        self.missing
            .iter()
            .filter(|(_, len)| **len <= room)
            .map(|(key, _)| key.clone())
            .collect()
    }

    fn snapshot(&self) -> ViewImages {
        Arc::new(
            self.entries
                .iter()
                .map(|(key, entry)| (key.clone(), Arc::clone(&entry.bytes)))
                .collect(),
        )
    }
}

/// What a session knows of the window its collection shows.
#[derive(Debug, Default)]
struct WindowState {
    /// The window the launcher shows. It rides on every update, so a call
    /// for a tick or a message keeps the list where the user scrolled it.
    current: Option<CollectionWindow>,
    /// The launcher asked for `current` and no reply answered it yet: the
    /// session has work even without events.
    asked: bool,
    /// Counts the asks, so a reply clears only the ask its call carried.
    asks: u64,
    /// The start and count of the window the last good reply answered.
    sent: Option<(u32, u32)>,
    /// The start and count of an ask whose tree held fewer items than the
    /// list has there. Asking it again would bring the same tree.
    short: Option<(u32, u32)>,
    /// A window came back empty under the current query and its record
    /// was written.
    cut_logged: bool,
}

impl WindowState {
    /// A new query starts at the top: what was asked and learnt under the
    /// old one no longer holds.
    fn reset(&mut self) {
        *self = Self {
            asks: self.asks,
            ..Self::default()
        };
    }
}

impl Slot {
    /// The session ends: its timers stop, and neither a setting change
    /// nor a held message reaches it any more.
    fn unsubscribe(&mut self) {
        if let Some(timers) = &self.subscribed.timers {
            timers.stop_all();
        }
        self.subscribed.selection = false;
        self.subscribed.settings.clear();
        self.held.clear();
    }

    /// The messages that have not reached the view yet.
    fn undelivered(&self) -> usize {
        self.held.len()
            + self
                .pending
                .iter()
                .filter(|queued| matches!(queued.event, QueuedEvent::Ui(UiEvent::Message(_))))
                .count()
    }
}

/// What the sessions' timers run on: the lane's timers, and the way a fire
/// reaches the lane as a `tick` of its session. `false` from the fire ends
/// the timer.
pub(super) struct SessionTimers {
    pub(super) timers: Arc<dyn Timers>,
    pub(super) fire: SessionFire,
}

/// Queues a `tick` of a key for a session.
pub(super) type SessionFire = Arc<dyn Fn(SessionId, &str) -> bool + Send + Sync>;

/// Timers that never fire, for the unit tests of this module.
#[cfg(test)]
impl Default for SessionTimers {
    fn default() -> Self {
        struct NoTimers;
        impl Timers for NoTimers {
            fn after(
                &self,
                _delay: std::time::Duration,
                _job: Box<dyn FnOnce() + Send>,
            ) -> super::TimerCancel {
                super::TimerCancel::none()
            }
        }
        Self {
            timers: Arc::new(NoTimers),
            fire: Arc::new(|_, _| false),
        }
    }
}

/// What a `notify` became.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Notified {
    /// Queued for the view's next call.
    pub(super) queued: usize,
    /// Held until the hold after a UI call passed.
    pub(super) held: usize,
    /// Dropped, as the session holds `MAX_UNDELIVERED` already.
    pub(super) dropped: usize,
}

/// What a session's turn on the drain runs.
#[derive(Debug)]
pub(super) enum SessionWork {
    Open(OpenView),
    Update {
        events: Vec<UiQueued>,
        /// Another owner woke the session's tasks: the call is wanted
        /// whatever its events come to.
        woke: bool,
        host: HostView,
        /// The window ask this call answers, by its count.
        ask: Option<u64>,
    },
    Close,
}

/// What follows a finished session call.
#[derive(Default)]
pub(super) struct Finished {
    /// The message to send, and where.
    pub(super) message: Option<(ViewSink, ViewMessage)>,
    /// The gadget scope asks for a call without events.
    pub(super) wake: bool,
    /// The sessions whose tasks the call woke, the session itself among
    /// them when it still has tasks ready, as far as the host reads them.
    pub(super) wake_sessions: Vec<SessionId>,
    /// Gadget-wide effects the call asked for, which the target honours.
    pub(super) gadget_effects: Vec<torchsnap_gadget_ui::Effect>,
    /// What the host did not take of the call's effects and subscriptions,
    /// one console line each.
    pub(super) warnings: Vec<String>,
}

#[cfg_attr(test, derive(Default))]
pub(super) struct Sessions {
    slots: BTreeMap<SessionId, Slot>,
    timers: SessionTimers,
    /// Sessions whose view heard `open` but not `close`, as the lane closed
    /// before it could tell them. Filled by `close_all` and by an orphaned
    /// open that returned `Ok`; the host reads it once the instance is idle.
    owed_close: Vec<SessionId>,
    /// What the lane tells its target of the sessions' phases, in order.
    marks: Vec<Mark>,
}

/// A change of a session's phase the target hears of.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Mark {
    /// The session ended, and a call of it may still be inside the guest or
    /// queued.
    Closed(SessionId),
    /// No call of the session can run any more.
    Forgotten(SessionId),
}

/// The key under which an event replaces a waiting one of the same kind.
/// An action and a message are barriers that nothing moves across.
fn coalescing_key(event: &QueuedEvent) -> Option<(&'static str, &str)> {
    let QueuedEvent::Ui(event) = event else {
        return None;
    };
    match event {
        UiEvent::Query(_) => Some(("query", "")),
        UiEvent::Selected(_) => Some(("selection", "")),
        UiEvent::Tick(key) => Some(("tick", key)),
        UiEvent::Setting { key, .. } => Some(("setting", key)),
        UiEvent::Action(_) | UiEvent::Message(_) => None,
    }
}

impl Sessions {
    pub(super) fn new(timers: SessionTimers) -> Self {
        Self {
            slots: BTreeMap::new(),
            timers,
            owed_close: Vec::new(),
            marks: Vec::new(),
        }
    }

    /// Queue the open of session `id`. Every slot counts against the cap,
    /// closing ones too, so after eight sessions in a row closed and not yet
    /// told, a ninth open is refused until one close call ran.
    pub(super) fn open(
        &mut self,
        id: SessionId,
        request: OpenView,
        sink: ViewSink,
    ) -> Result<(), OpenRefused> {
        if self.slots.len() >= MAX_SESSIONS {
            return Err(OpenRefused::TooMany(self.slots.len()));
        }
        // The launcher shows one view at a time and closes the one it
        // showed first, so a second live session of the gadget is a bug.
        let live = self.slots.values().any(|slot| {
            matches!(
                slot.phase,
                Phase::Opening(_) | Phase::Running { .. } | Phase::Open
            )
        });
        if live {
            return Err(OpenRefused::AlreadyOpen);
        }
        self.slots.insert(
            id,
            Slot {
                view: request.view.clone(),
                tables: ActionTables::default(),
                subscribed: Subscribed::default(),
                held: Vec::new(),
                phase: Phase::Opening(request),
                pending: Vec::new(),
                sink,
                next_seq: 0,
                version: 0,
                resend: false,
                window: WindowState::default(),
                images: ImageStore::default(),
                markdown: ViewMarkdown::default(),
                marked_closed: false,
                woken: false,
                wake_timed: false,
                task_panicked: false,
                own_wake_run: 0,
            },
        );
        Ok(())
    }

    /// Queue `event` for session `id` and return its `seq`. An event that
    /// has a key replaces a waiting one of the same key in place, unless an
    /// action or a message sits between them: what the view did on that
    /// barrier may depend on the earlier value.
    pub(super) fn send(
        &mut self,
        id: SessionId,
        event: UiEvent,
        stamp: Option<UserStamp>,
    ) -> Option<u64> {
        let slot = self.slots.get_mut(&id)?;
        if !matches!(
            slot.phase,
            Phase::Opening(_) | Phase::Running { .. } | Phase::Open
        ) {
            return None;
        }
        if matches!(event, UiEvent::Query(_)) {
            slot.window.reset();
        }
        slot.next_seq += 1;
        let queued = UiQueued {
            gadget: caused_by_gadget(&event, stamp),
            event: QueuedEvent::Ui(event),
            stamp,
            seq: slot.next_seq,
        };
        if let Some(key) = coalescing_key(&queued.event) {
            for waiting in slot.pending.iter_mut().rev() {
                match coalescing_key(&waiting.event) {
                    None => break,
                    Some(other) if other == key => {
                        // The newer text and seq, and the newer stamp: an
                        // unstamped echo never erases the stamp of the
                        // keystroke it replaces.
                        let stamp = match (waiting.stamp, queued.stamp) {
                            (Some(old), Some(new)) if old.value > new.value => Some(old),
                            (old, None) => old,
                            (_, new) => new,
                        };
                        // The gadget's echo merged with the user's text
                        // keeps the call the gadget's own.
                        let gadget = waiting.gadget || queued.gadget;
                        *waiting = UiQueued {
                            stamp,
                            gadget,
                            ..queued
                        };
                        return Some(slot.next_seq);
                    }
                    Some(_) => {}
                }
            }
        }
        slot.pending.push(queued);
        Some(slot.next_seq)
    }

    /// Queue the completion of a request a task of session `id` started,
    /// with the stamp it carries. `false` when the session takes none: it
    /// is closing or gone.
    pub(super) fn completed(
        &mut self,
        id: SessionId,
        request: u64,
        stamp: Option<UserStamp>,
    ) -> bool {
        let Some(slot) = self.slots.get_mut(&id) else {
            return false;
        };
        if !matches!(
            slot.phase,
            Phase::Opening(_) | Phase::Running { .. } | Phase::Open
        ) {
            return false;
        }
        // The completion belongs to no `seq` of the launcher's, and joins
        // `pending` behind whatever waits there. A running call has taken
        // its events out, so a completion that lands meanwhile runs in the
        // call after it.
        slot.pending.push(UiQueued {
            event: QueuedEvent::Completed(request),
            stamp,
            seq: 0,
            // A completion that inherited a user's stamp continues that
            // input; one without a stamp is the gadget's own doing.
            gadget: stamp.is_none(),
        });
        true
    }

    /// A task of the native view of session `id` finished, and its output
    /// waits under `task` in the view's host. The event has no stamp: a
    /// task of a native view lends none. `false` when the session takes no
    /// event any more.
    pub(super) fn task_done(&mut self, id: SessionId, task: u64) -> bool {
        let Some(slot) = self.slots.get_mut(&id) else {
            return false;
        };
        if !matches!(
            slot.phase,
            Phase::Opening(_) | Phase::Running { .. } | Phase::Open
        ) {
            return false;
        }
        slot.pending.push(UiQueued {
            event: QueuedEvent::TaskDone(task),
            stamp: None,
            seq: 0,
            // No user stamp: the task's output is the view's own doing.
            gadget: true,
        });
        true
    }

    /// A task of the native view of session `id` panicked: the session ends
    /// as it does when host code panics in its call. Returns the end for the
    /// launcher.
    pub(super) fn task_failed(&mut self, id: SessionId) -> Option<(ViewSink, ViewMessage)> {
        let slot = self.slots.get_mut(&id)?;
        match slot.phase {
            Phase::Open => {
                slot.phase = Phase::Closing;
                slot.pending.clear();
                slot.unsubscribe();
                mark_closed(&mut self.marks, id, slot);
                Some((
                    slot.sink.clone(),
                    ViewMessage::Ended {
                        session: id,
                        reason: EndReason::Failed,
                    },
                ))
            }
            // The open is in the guest; its result is turned into the same
            // end when it returns.
            Phase::Running { .. } => {
                slot.task_panicked = true;
                None
            }
            _ => None,
        }
    }

    /// Queue the action in `slot` of the stop at `path` of tree `version`
    /// of session `id` as a stamped `action` event.
    pub(super) fn activate(
        &mut self,
        id: SessionId,
        version: u64,
        path: &str,
        slot: ActionSlot,
        stamp: UserStamp,
    ) -> Option<Activated> {
        let session = self.slots.get(&id)?;
        if !matches!(session.phase, Phase::Open) {
            return None;
        }
        let action = session.tables.find(version, path, slot)?.clone();
        let view = session.view.clone();
        let seq = self.send(id, UiEvent::Action(action.command), Some(stamp))?;
        Some(Activated {
            view,
            item_key: action.item_key,
            seq,
        })
    }

    /// The launcher shows `window` of session `id`'s collection. `true` when
    /// that makes work: an ask for the window the last reply answered, or
    /// for one that came back short, only updates what later calls carry.
    pub(super) fn want_window(&mut self, id: SessionId, window: CollectionWindow) -> bool {
        let Some(slot) = self.slots.get_mut(&id) else {
            return false;
        };
        if !matches!(slot.phase, Phase::Open) {
            return false;
        }
        let range = Some((window.start, window.count));
        let known = slot.window.short == range || (!slot.resend && slot.window.sent == range);
        slot.window.current = Some(window);
        if known {
            return false;
        }
        slot.window.asks += 1;
        slot.window.asked = true;
        true
    }

    /// The markdown link at `path` of tree `version` of session `id`.
    pub(super) fn link(
        &self,
        id: SessionId,
        version: u64,
        path: &str,
    ) -> Result<ValidLink, LinkRefused> {
        let slot = self.slots.get(&id).ok_or(LinkRefused::NotOpen)?;
        if !matches!(slot.phase, Phase::Open) {
            return Err(LinkRefused::NotOpen);
        }
        slot.tables
            .find_link(version, path)
            .cloned()
            .ok_or(LinkRefused::NoSuchLink)
    }

    /// The launcher painted tree `version` of session `id`. `true` when
    /// that makes work: the view hears which of its images to send again.
    pub(super) fn report_painted(&mut self, id: SessionId, version: u64) -> bool {
        let Some(slot) = self.slots.get_mut(&id) else {
            return false;
        };
        slot.tables.painted(version);
        slot.images.painted(version);
        matches!(slot.phase, Phase::Open) && !slot.images.ready(slot.version).is_empty()
    }

    /// End session `id` as the launcher asks.
    pub(super) fn close(&mut self, id: SessionId) {
        let Some(slot) = self.slots.get_mut(&id) else {
            return;
        };
        match slot.phase {
            // The guest never heard of it.
            Phase::Opening(_) => {
                self.slots.remove(&id);
            }
            Phase::Running { .. } => {
                slot.phase = Phase::ClosedWhileRunning;
                mark_closed(&mut self.marks, id, slot);
            }
            Phase::Open => {
                slot.phase = Phase::Closing;
                slot.pending.clear();
                slot.unsubscribe();
                mark_closed(&mut self.marks, id, slot);
            }
            Phase::Closing | Phase::ClosedWhileRunning | Phase::CloseRunning | Phase::Orphaned => {}
        }
    }

    /// The gadget scope took a change of setting `key`: each open session
    /// that subscribed to it hears `setting-changed`. `true` when one did.
    pub(super) fn setting_changed(&mut self, key: &str, value: &str) -> bool {
        let subscribed: Vec<SessionId> = self
            .slots
            .iter()
            .filter(|(_, slot)| {
                matches!(slot.phase, Phase::Open) && slot.subscribed.settings.contains(key)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in &subscribed {
            self.send(
                *id,
                UiEvent::Setting {
                    key: key.to_owned(),
                    value: value.to_owned(),
                },
                None,
            );
        }
        !subscribed.is_empty()
    }

    /// A `notify` of the gadget for session `target`, or for every session
    /// when `None`. A session that is not this lane's, or that closes,
    /// hears nothing. `hold` keeps the message until `release_held`.
    pub(super) fn notify(
        &mut self,
        target: Option<SessionId>,
        message: &str,
        hold: bool,
    ) -> Notified {
        let ids: Vec<SessionId> = self
            .slots
            .iter()
            .filter(|(id, slot)| {
                target.is_none_or(|target| target == **id)
                    && matches!(
                        slot.phase,
                        Phase::Opening(_) | Phase::Running { .. } | Phase::Open
                    )
            })
            .map(|(id, _)| *id)
            .collect();
        let mut notified = Notified::default();
        for id in ids {
            let slot = self.slots.get_mut(&id).expect("listed above");
            if slot.undelivered() >= MAX_UNDELIVERED {
                notified.dropped += 1;
            } else if hold {
                slot.held.push(message.to_owned());
                notified.held += 1;
            } else {
                self.send(id, UiEvent::Message(message.to_owned()), None);
                notified.queued += 1;
            }
        }
        notified
    }

    /// The hold after a UI call passed: the held messages queue for their
    /// views. `true` when one did.
    pub(super) fn release_held(&mut self) -> bool {
        let held: Vec<(SessionId, Vec<String>)> = self
            .slots
            .iter_mut()
            .filter(|(_, slot)| !slot.held.is_empty())
            .map(|(id, slot)| (*id, std::mem::take(&mut slot.held)))
            .collect();
        for (id, messages) in &held {
            for message in messages {
                self.send(*id, UiEvent::Message(message.clone()), None);
            }
        }
        !held.is_empty()
    }

    fn has_work(slot: &Slot) -> bool {
        match slot.phase {
            Phase::Opening(_) | Phase::Closing => true,
            Phase::Open => {
                !slot.pending.is_empty()
                    || slot.woken
                    || slot.window.asked
                    || !slot.images.ready(slot.version).is_empty()
            }
            Phase::Running { .. }
            | Phase::ClosedWhileRunning
            | Phase::CloseRunning
            | Phase::Orphaned => false,
        }
    }

    /// The first session after `after` in id order that has work, then the
    /// first from the start: the sessions take turns.
    pub(super) fn next_with_work(&self, after: Option<SessionId>) -> Option<SessionId> {
        self.slots
            .iter()
            .filter(|(id, _)| after.is_none_or(|after| **id > after))
            .find(|(_, slot)| Self::has_work(slot))
            .map(|(id, _)| *id)
    }

    /// The first session with work whose id is at most `upto`.
    pub(super) fn first_with_work_upto(&self, upto: SessionId) -> Option<SessionId> {
        self.slots
            .iter()
            .filter(|(id, _)| **id <= upto)
            .find(|(_, slot)| Self::has_work(slot))
            .map(|(id, _)| *id)
    }

    /// Take the work of session `id` for its turn on the drain.
    pub(super) fn take_work(&mut self, id: SessionId) -> Option<SessionWork> {
        let slot = self.slots.get_mut(&id)?;
        match std::mem::replace(&mut slot.phase, Phase::Open) {
            Phase::Opening(request) => {
                slot.phase = Phase::Running {
                    entry: if request.rebuild {
                        UpdateEntry::Rebuild
                    } else {
                        UpdateEntry::OpenUser
                    },
                };
                Some(SessionWork::Open(request))
            }
            // `resend` stays set until a reply other than an error answers
            // it, so a call that fails asks again next time.
            Phase::Open if Self::has_work(slot) => {
                let events = std::mem::take(&mut slot.pending);
                // The view starts a new query at the top, so an ask from
                // before the query's tree arrived points into the old list.
                if events
                    .iter()
                    .any(|queued| matches!(queued.event, QueuedEvent::Ui(UiEvent::Query(_))))
                {
                    slot.window.reset();
                }
                let woke = std::mem::take(&mut slot.woken);
                Some(SessionWork::Update {
                    events,
                    woke,
                    host: HostView {
                        resend: slot.resend,
                        window: slot.window.current.clone(),
                        images_missing: slot.images.ready(slot.version),
                    },
                    ask: slot.window.asked.then_some(slot.window.asks),
                })
            }
            Phase::Closing => {
                slot.phase = Phase::CloseRunning;
                Some(SessionWork::Close)
            }
            other => {
                slot.phase = other;
                None
            }
        }
    }

    /// Decide what a finished call of session `id` becomes. `outcome` is
    /// `None` for a close call, `Err` when host code panicked. A lane that
    /// closed meanwhile has ended every session already.
    pub(super) fn finish(
        &mut self,
        id: SessionId,
        work: &SessionWork,
        outcome: Result<Option<SessionOutcome>, ()>,
        lane_closed: bool,
    ) -> Finished {
        if lane_closed {
            // Every launcher heard `Ended` already. An orphaned open that
            // reached the view leaves it owed a close.
            if let Some(slot) = self.slots.remove(&id)
                && matches!(slot.phase, Phase::Orphaned)
                && matches!(work, SessionWork::Open(_))
                && matches!(outcome, Ok(Some(SessionOutcome { reply: Ok(_), .. })))
            {
                self.owed_close.push(id);
            }
            return Finished::default();
        }
        if matches!(work, SessionWork::Close) {
            if let Some(slot) = self.slots.remove(&id) {
                forget(&mut self.marks, id, slot);
            }
            return Finished::default();
        }
        // A task that panicked while the open ran ends the session as host
        // code panicking in the call would.
        let outcome = if self.slots.get(&id).is_some_and(|slot| slot.task_panicked) {
            Err(())
        } else {
            outcome
        };
        let Ok(Some(outcome)) = outcome else {
            // A panic in host code leaves the session nothing to show. The
            // view still hears its close, so its model goes; the launcher's
            // own close finds the session closing already.
            return match self.slots.get_mut(&id) {
                Some(slot) => {
                    slot.phase = Phase::Closing;
                    slot.pending.clear();
                    slot.unsubscribe();
                    mark_closed(&mut self.marks, id, slot);
                    Finished {
                        message: Some((
                            slot.sink.clone(),
                            ViewMessage::Ended {
                                session: id,
                                reason: EndReason::Failed,
                            },
                        )),
                        wake: false,
                        ..Finished::default()
                    }
                }
                None => Finished::default(),
            };
        };
        let wake = outcome.wake_gadget;
        let wake_sessions: Vec<SessionId> = match &outcome.reply {
            Ok(reply) => reply.wake.iter().copied().take(MOST_WOKEN).collect(),
            Err(_) => Vec::new(),
        };
        let named_itself = wake_sessions.contains(&id);
        let Some(slot) = self.slots.get_mut(&id) else {
            return Finished {
                message: None,
                wake,
                wake_sessions,
                ..Finished::default()
            };
        };
        match (work, &slot.phase) {
            (SessionWork::Open(_), Phase::ClosedWhileRunning) => {
                if outcome.reply.is_ok() {
                    slot.phase = Phase::Closing;
                } else if let Some(slot) = self.slots.remove(&id) {
                    forget(&mut self.marks, id, slot);
                }
                Finished {
                    message: None,
                    wake,
                    wake_sessions,
                    ..Finished::default()
                }
            }
            (SessionWork::Open(request), Phase::Running { entry }) => {
                let entry = *entry;
                match outcome.reply {
                    Ok(reply) => {
                        slot.phase = Phase::Open;
                        let mut warnings = subscribe(&self.timers, id, slot, &reply);
                        // The open the user asked for, which carries their
                        // stamp, answers the user; a rebuild answers nothing
                        // they did.
                        let answers_input = !request.rebuild && request.stamp.is_some();
                        // An open, a rebuild included, answers whoever
                        // asked for the view; it is no change of the
                        // gadget's own.
                        let (message, judged) = publish(
                            id,
                            slot,
                            reply,
                            entry,
                            Answered {
                                stamp: request.stamp,
                                covered: 0,
                                answers_input,
                                gadget_initiated: false,
                            },
                        );
                        warnings.extend(judged.dropped);
                        warnings.extend(note_own_wake(slot, named_itself));
                        Finished {
                            message: Some((slot.sink.clone(), message)),
                            wake,
                            wake_sessions,
                            gadget_effects: judged.gadget,
                            warnings,
                        }
                    }
                    Err(reason) => {
                        let slot = self.slots.remove(&id).expect("looked up above");
                        let sink = slot.sink.clone();
                        forget(&mut self.marks, id, slot);
                        Finished {
                            message: Some((
                                sink,
                                ViewMessage::Failed {
                                    session: id,
                                    reason,
                                },
                            )),
                            wake,
                            ..Finished::default()
                        }
                    }
                }
            }
            (
                SessionWork::Update {
                    events, host, ask, ..
                },
                Phase::Open,
            ) => {
                let covered = events.iter().map(|queued| queued.seq).max().unwrap_or(0);
                let stamp = events
                    .iter()
                    .filter_map(|queued| queued.stamp)
                    .max_by_key(|stamp| stamp.value);
                // Only user-caused events carry a stamp, so an unstamped echo
                // of a `set-query` or a selection answers nothing typed.
                let answers_input = events.iter().any(|queued| {
                    queued.stamp.is_some()
                        && matches!(
                            queued.event,
                            QueuedEvent::Ui(UiEvent::Query(_) | UiEvent::Action(_))
                        )
                });
                let gadget_initiated = events.iter().any(|queued| queued.gadget);
                let mut warnings = Vec::new();
                // An answered ask is done; a failed call drops it too, so a
                // failing view is not called again and again, and the same
                // ask runs again when the launcher repeats it.
                if *ask == Some(slot.window.asks) {
                    slot.window.asked = false;
                }
                // The view heard which keys to send again; it answers in
                // this call or later, so the list goes either way.
                for key in &host.images_missing {
                    slot.images.missing.remove(key);
                }
                let (message, judged) = match outcome.reply {
                    Ok(reply) => {
                        warnings = subscribe(&self.timers, id, slot, &reply);
                        if let Some(asked) = &host.window {
                            slot.window.sent = Some((asked.start, asked.count));
                        }
                        warnings.extend(judge_window(
                            &mut slot.window,
                            host.window.as_ref(),
                            &reply.tree,
                        ));
                        publish(
                            id,
                            slot,
                            reply,
                            UpdateEntry::Update,
                            Answered {
                                stamp,
                                covered,
                                answers_input,
                                gadget_initiated,
                            },
                        )
                    }
                    // The session stays with its last good tree and its
                    // subscriptions; the reply carried no tree, so nothing
                    // asks for a resend.
                    Err(failed) => (
                        ViewMessage::Update {
                            session: id,
                            version: slot.version,
                            tree: None,
                            refused: None,
                            failed: Some(failed),
                            subscribes_selection: slot.subscribed.selection,
                            covered,
                            effects: Vec::new(),
                            stamp,
                            entry: UpdateEntry::Update,
                            gadget_initiated,
                            images: slot.images.snapshot(),
                            markdown: Arc::clone(&slot.markdown),
                        },
                        Judged {
                            gadget: Vec::new(),
                            dropped: Vec::new(),
                        },
                    ),
                };
                warnings.extend(judged.dropped);
                warnings.extend(note_own_wake(slot, named_itself));
                Finished {
                    message: Some((slot.sink.clone(), message)),
                    wake,
                    wake_sessions,
                    gadget_effects: judged.gadget,
                    warnings,
                }
            }
            // The session closed while its call ran: the result goes, the
            // gadget-scope wake stays.
            _ => Finished {
                message: None,
                wake,
                wake_sessions,
                ..Finished::default()
            },
        }
    }

    /// End every session, as the gadget crashed or was turned off: each
    /// launcher hears `Ended`. A session whose view heard `open` and not
    /// `close` becomes owed a close; one whose open still runs becomes
    /// owed when that open returns `Ok`. Safe to call again on a closed
    /// lane, as the quit ends the sessions and the gadget's stop ends them
    /// again: an open the first call left running has heard its end and
    /// stays to be owed its close.
    /// Whether session `id` is still in the table.
    pub(super) fn has(&self, id: SessionId) -> bool {
        self.slots.contains_key(&id)
    }

    pub(super) fn close_all(&mut self, reason: EndReason) {
        for (id, mut slot) in std::mem::take(&mut self.slots) {
            if matches!(slot.phase, Phase::Orphaned) {
                self.slots.insert(id, slot);
                continue;
            }
            crate::best_effort::discard(
                slot.sink.send(ViewMessage::Ended {
                    session: id,
                    reason,
                }),
                "the launcher may have dropped its receiver",
            );
            match slot.phase {
                Phase::Open | Phase::Closing => self.owed_close.push(id),
                Phase::Running { .. } | Phase::ClosedWhileRunning => {
                    slot.phase = Phase::Orphaned;
                    slot.pending.clear();
                    self.slots.insert(id, slot);
                }
                Phase::Opening(_) | Phase::CloseRunning | Phase::Orphaned => {}
            }
        }
    }

    /// Whether session `id` is open: its tasks may be woken.
    pub(super) fn is_open(&self, id: SessionId) -> bool {
        self.slots
            .get(&id)
            .is_some_and(|slot| matches!(slot.phase, Phase::Open))
    }

    /// Another owner woke the tasks of session `id`: its next call has no
    /// event to carry them. `false` when the session is not open.
    pub(super) fn mark_woken(&mut self, id: SessionId) -> bool {
        match self.slots.get_mut(&id) {
            Some(slot) if matches!(slot.phase, Phase::Open) => {
                slot.woken = true;
                true
            }
            _ => false,
        }
    }

    /// A floor timer for the wake of session `id` is wanted. `true` when
    /// none runs yet, so the caller arms it.
    pub(super) fn arm_wake_timer(&mut self, id: SessionId) -> bool {
        match self.slots.get_mut(&id) {
            Some(slot) if matches!(slot.phase, Phase::Open) && !slot.wake_timed => {
                slot.wake_timed = true;
                true
            }
            _ => false,
        }
    }

    /// The floor timer of session `id` fired.
    pub(super) fn wake_timer_fired(&mut self, id: SessionId) -> bool {
        if let Some(slot) = self.slots.get_mut(&id) {
            slot.wake_timed = false;
        }
        self.mark_woken(id)
    }

    /// What the target has not heard yet of the sessions' phases, emptied.
    pub(super) fn take_marks(&mut self) -> Vec<Mark> {
        std::mem::take(&mut self.marks)
    }

    /// The sessions owed a close, emptied.
    pub(super) fn take_owed_closes(&mut self) -> Vec<SessionId> {
        std::mem::take(&mut self.owed_close)
    }

    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        self.slots.len()
    }

    /// An open session `id`, put in place without the launcher's guard.
    #[cfg(test)]
    pub(super) fn force_open_for_test(&mut self, id: SessionId, sink: ViewSink) {
        self.slots.insert(
            id,
            Slot {
                phase: Phase::Open,
                view: "forced".into(),
                tables: ActionTables::default(),
                subscribed: Subscribed::default(),
                held: Vec::new(),
                pending: Vec::new(),
                sink,
                next_seq: 0,
                version: 0,
                resend: false,
                window: WindowState::default(),
                images: ImageStore::default(),
                markdown: ViewMarkdown::default(),
                marked_closed: false,
                woken: false,
                wake_timed: false,
                task_panicked: false,
                own_wake_run: 0,
            },
        );
    }
}

/// How many calls in a row may name their own session in `wake` before the
/// console says so.
const RUNAWAY_OWN_WAKES: u32 = 200;

/// Counts the calls in a row whose result named the session itself, and
/// words the record once, at the 200th.
fn note_own_wake(slot: &mut Slot, named_itself: bool) -> Option<String> {
    if !named_itself {
        slot.own_wake_run = 0;
        return None;
    }
    slot.own_wake_run += 1;
    (slot.own_wake_run == RUNAWAY_OWN_WAKES).then(|| {
        format!("a view of the gadget asked to be called again {RUNAWAY_OWN_WAKES} times in a row")
    })
}

/// The session ended: the target hears of it once.
fn mark_closed(marks: &mut Vec<Mark>, id: SessionId, slot: &mut Slot) {
    if !std::mem::replace(&mut slot.marked_closed, true) {
        marks.push(Mark::Closed(id));
    }
}

/// `slot` leaves the table after the last call of its session returned.
fn forget(marks: &mut Vec<Mark>, id: SessionId, slot: Slot) {
    if !slot.marked_closed {
        marks.push(Mark::Closed(id));
    }
    marks.push(Mark::Forgotten(id));
}

/// Make the reply's list what session `id` listens to, and return the
/// warnings for what it may not have. A refused tree's list applies too:
/// the list does not depend on the tree.
fn subscribe(
    timers: &SessionTimers,
    id: SessionId,
    slot: &mut Slot,
    reply: &crate::views::SessionReply,
) -> Vec<String> {
    let set = slot
        .subscribed
        .timers
        .get_or_insert_with(|| TimerSet::new(Arc::clone(&timers.timers)));
    let fire = Arc::clone(&timers.fire);
    let fire: Fire = Arc::new(move |key| fire(id, key));
    let interest = set.apply_session(&reply.subscriptions, &fire);
    slot.subscribed.selection = interest.selection;
    slot.subscribed.settings = interest.settings;
    interest.warnings
}

/// Holds back the footer lines of a session's update: the text of a
/// failed call and each `show-message`. A session earns one line per
/// note window, so a view that fails or talks on every keystroke does not
/// make the launcher's footer flicker; the lines it lets through are
/// cleaned and cut like any gadget text.
///
/// A `show-message` it holds back is reported: the returned record text,
/// at most one per session per note window, so a view that sets a line on
/// every keystroke is named once per window and not once per key. The lines
/// held after a record are counted into the next one. A held-back failure
/// line is not reported here, since the failed call wrote its own record.
pub(super) fn limit_lines(
    notes: &GadgetNotes,
    held: &mut HeldLines,
    now: Instant,
    message: &mut ViewMessage,
) -> Option<String> {
    let ViewMessage::Update {
        session,
        failed,
        effects,
        ..
    } = message
    else {
        return None;
    };
    let key = format!("session {}", session.0);
    if let Some(text) = failed.take() {
        *failed = notes.note(&key, &text).map(|note| note.text);
    }
    let mut record = None;
    let mut held_now = Vec::new();
    effects.retain_mut(|effect| match effect {
        Effect::ShowMessage(text) => match notes.note(&key, text) {
            Some(note) => {
                *text = note.text;
                true
            }
            None => {
                held_now.push(std::mem::take(text));
                false
            }
        },
        _ => true,
    });
    for text in held_now {
        if let Some(line) = held.hold(*session, now, &text) {
            record = Some(line);
        }
    }
    record
}

/// What each session's held-back footer lines were last reported as.
#[derive(Default)]
pub(super) struct HeldLines {
    sessions: HashMap<SessionId, HeldSince>,
}

struct HeldSince {
    /// When the last record about the session's held lines was written.
    recorded_at: Instant,
    /// The lines held since then, not named in a record yet.
    unrecorded: usize,
}

impl HeldLines {
    /// The session ended: it leaves the table, and the lines it held since
    /// its last record are named.
    pub(super) fn end(&mut self, session: SessionId) -> Option<String> {
        let unrecorded = self.sessions.remove(&session)?.unrecorded;
        match unrecorded {
            0 => None,
            1 => Some("1 more footer line of a view was held back before it ended".to_owned()),
            more => Some(format!(
                "{more} more footer lines of a view were held back before it ended"
            )),
        }
    }

    /// Every session ended, as the gadget was turned off.
    pub(super) fn end_all(&mut self) -> Vec<String> {
        let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
        sessions
            .into_iter()
            .filter_map(|session| self.end(session))
            .collect()
    }

    /// Notes one held-back line of `session`; the record text when it is
    /// the first of a window.
    fn hold(&mut self, session: SessionId, now: Instant, text: &str) -> Option<String> {
        // A session that held nothing for a window has nothing to count.
        self.sessions.retain(|_, since| {
            since.unrecorded > 0 || now.saturating_duration_since(since.recorded_at) < NOTE_WINDOW
        });
        if let Some(since) = self.sessions.get_mut(&session)
            && now.saturating_duration_since(since.recorded_at) < NOTE_WINDOW
        {
            since.unrecorded += 1;
            return None;
        }
        let earlier = self
            .sessions
            .insert(
                session,
                HeldSince {
                    recorded_at: now,
                    unrecorded: 0,
                },
            )
            .map_or(0, |since| since.unrecorded);
        let line = crate::gadget_notes::line(text);
        Some(match earlier {
            0 => format!("Held back a view's footer line (one per 2 s): {line}"),
            more => format!(
                "Held back a view's footer line (one per 2 s): {line}; \
                 {more} more held back since the last record"
            ),
        })
    }
}

/// Whether the tree answered the window its call carried with every item
/// the list has there. A short window is remembered, so the same ask does
/// not run again; one that came back empty writes a record once per
/// query, since the view's items then take more nodes than a tree holds.
/// A tree at another offset answered something else and is not judged.
fn judge_window(
    state: &mut WindowState,
    asked: Option<&CollectionWindow>,
    tree: &TreeReply,
) -> Option<String> {
    let (Some(asked), TreeReply::Valid(view)) = (asked, tree) else {
        return None;
    };
    let collection = view.collection()?;
    if collection.offset() != asked.start {
        return None;
    }
    let expected = asked
        .count
        .min(collection.total().saturating_sub(asked.start));
    let delivered = u32::try_from(collection.items().len()).unwrap_or(u32::MAX);
    if delivered >= expected {
        state.short = None;
        return None;
    }
    state.short = Some((asked.start, asked.count));
    if delivered > 0 || state.cut_logged {
        return None;
    }
    state.cut_logged = true;
    Some(format!(
        "A window of {} items from item {} came back empty: one item takes more nodes than a tree holds",
        asked.count, asked.start
    ))
}

/// Whether the gadget, not the user, caused `event`. The launcher's own
/// report of where the selection rests carries no stamp yet follows the
/// user's keys, so it is not the gadget's.
fn caused_by_gadget(event: &UiEvent, stamp: Option<UserStamp>) -> bool {
    match event {
        UiEvent::Tick(_) | UiEvent::Setting { .. } | UiEvent::Message(_) => true,
        UiEvent::Query(_) => stamp.is_none(),
        UiEvent::Selected(_) | UiEvent::Action(_) => false,
    }
}

/// What a finished call's events were, for the message it publishes.
struct Answered {
    /// The newest user stamp among them.
    stamp: Option<UserStamp>,
    /// The highest `seq` among them.
    covered: u64,
    /// They held a stamped query change or action, or the user's open.
    answers_input: bool,
    /// They held an event no user input caused.
    gadget_initiated: bool,
}

/// The `Update` of a call whose reply arrived for an open session.
fn publish(
    id: SessionId,
    slot: &mut Slot,
    reply: crate::views::SessionReply,
    entry: UpdateEntry,
    answered: Answered,
) -> (ViewMessage, Judged) {
    let Answered {
        stamp,
        covered,
        answers_input,
        gadget_initiated,
    } = answered;
    let refused_tree = matches!(reply.tree, TreeReply::Refused(_));
    let kind = CallKind {
        entry,
        stamped: stamp.is_some(),
        answers_input,
        refused: refused_tree,
    };
    let judged = judge_view_effects(kind, reply.effects);
    let images = reply.images;
    let named = reply.named_images;
    let markdown = reply.markdown;
    let links = reply.links;
    let (tree, refused) = match reply.tree {
        TreeReply::Same => {
            slot.resend = false;
            (None, None)
        }
        TreeReply::Valid(tree) => {
            slot.version += 1;
            slot.resend = false;
            let mut table = ActionTable::of(&tree);
            table.links = links.into_iter().collect();
            slot.tables.push(slot.version, table);
            slot.markdown = Arc::new(markdown);
            (Some(tree), None)
        }
        TreeReply::Refused(reason) => {
            slot.resend = true;
            (None, Some(reason))
        }
    };
    // A valid tree decides which bytes the session keeps; the bytes of the
    // call are then taken against it, also when the call sent no tree.
    if let Some(named) = named
        && tree.is_some()
    {
        slot.images.name(named, slot.version);
    }
    slot.images.admit(images, slot.version);
    let message = ViewMessage::Update {
        session: id,
        version: slot.version,
        tree,
        refused,
        failed: None,
        subscribes_selection: slot.subscribed.selection,
        covered,
        effects: judged.ui,
        stamp,
        entry,
        gadget_initiated,
        images: slot.images.snapshot(),
        markdown: Arc::clone(&slot.markdown),
    };
    let dropped = judged
        .dropped
        .iter()
        .map(|effect| {
            format!(
                "Dropped the {effect} effect of a view's {}: it has no meaning there",
                kind.name()
            )
        })
        .collect();
    (
        message,
        Judged {
            gadget: judged.gadget,
            dropped,
        },
    )
}

/// What a published call leaves for the target beside its message.
pub(super) struct Judged {
    gadget: Vec<torchsnap_gadget_ui::Effect>,
    dropped: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::SessionReply;
    use crate::wasm::runtime::clock::Clock as _;

    fn quiet() -> ViewSink {
        tokio::sync::mpsc::unbounded_channel().0
    }

    fn request() -> OpenView {
        OpenView {
            view: "list".into(),
            argument: None,
            query: String::new(),
            stamp: None,
            rebuild: false,
            remembered: None,
        }
    }

    fn ok() -> SessionOutcome {
        SessionOutcome {
            reply: Ok(SessionReply {
                tree: TreeReply::Same,
                effects: Vec::new(),
                subscriptions: Vec::new(),
                ..SessionReply::default()
            }),
            wake_gadget: false,
        }
    }

    /// Sessions with session 1 open and its open finished.
    fn one_open() -> Sessions {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        let work = sessions.take_work(SessionId(1)).expect("the open");
        sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
        sessions
    }

    fn pending(sessions: &mut Sessions) -> Vec<(UiEvent, u64)> {
        match sessions.take_work(SessionId(1)) {
            Some(SessionWork::Update { events, .. }) => events
                .into_iter()
                .map(|queued| {
                    (
                        queued.event.into_ui().expect("a launcher event"),
                        queued.seq,
                    )
                })
                .collect(),
            other => panic!("expected an update, got {other:?}"),
        }
    }

    fn query(text: &str) -> UiEvent {
        UiEvent::Query(text.into())
    }

    fn tick(key: &str) -> UiEvent {
        UiEvent::Tick(key.into())
    }

    #[test]
    fn two_query_changes_merge_in_place_with_the_newer_seq() {
        let mut sessions = one_open();
        let id = SessionId(1);
        sessions.send(id, query("a"), None);
        sessions.send(id, tick("t"), None);
        sessions.send(id, query("ab"), None);

        assert_eq!(pending(&mut sessions), [(query("ab"), 3), (tick("t"), 2)]);
    }

    #[test]
    fn an_event_after_a_barrier_appends() {
        for barrier in [UiEvent::Action("go".into()), UiEvent::Message("m".into())] {
            let mut sessions = one_open();
            let id = SessionId(1);
            sessions.send(id, query("a"), None);
            sessions.send(id, barrier.clone(), None);
            sessions.send(id, query("b"), None);

            let events: Vec<UiEvent> = pending(&mut sessions).into_iter().map(|e| e.0).collect();
            assert_eq!(
                events,
                [query("a"), barrier.clone(), query("b")],
                "{barrier:?}"
            );
        }
    }

    #[test]
    fn ticks_and_settings_merge_per_key_and_selections_merge() {
        let mut sessions = one_open();
        let id = SessionId(1);
        for event in [
            tick("x"),
            tick("y"),
            tick("x"),
            UiEvent::Setting {
                key: "units".into(),
                value: "1".into(),
            },
            UiEvent::Selected(Some("a".into())),
            UiEvent::Setting {
                key: "units".into(),
                value: "2".into(),
            },
            UiEvent::Selected(None),
        ] {
            sessions.send(id, event, None);
        }

        let events: Vec<UiEvent> = pending(&mut sessions).into_iter().map(|e| e.0).collect();
        assert_eq!(
            events,
            [
                tick("x"),
                tick("y"),
                UiEvent::Setting {
                    key: "units".into(),
                    value: "2".into()
                },
                UiEvent::Selected(None),
            ]
        );
    }

    #[test]
    fn the_view_sees_the_newest_value_before_an_action_and_none_from_after_it() {
        let mut sessions = one_open();
        let id = SessionId(1);
        sessions.send(id, query("a"), None);
        sessions.send(id, query("ab"), None);
        sessions.send(id, UiEvent::Action("copy".into()), None);
        sessions.send(id, query("abc"), None);

        let events: Vec<UiEvent> = pending(&mut sessions).into_iter().map(|e| e.0).collect();
        assert_eq!(
            events,
            [query("ab"), UiEvent::Action("copy".into()), query("abc")]
        );
    }

    #[test]
    fn an_unstamped_replacement_keeps_the_stamp_of_the_keystroke() {
        let stamp = |value| UserStamp {
            value,
            user_event_at: std::time::Instant::now(),
        };
        let mut sessions = one_open();
        let id = SessionId(1);
        sessions.send(id, query("a"), Some(stamp(4)));
        sessions.send(id, query("ab"), None);
        sessions.send(id, tick("t"), Some(stamp(9)));
        sessions.send(id, tick("t"), Some(stamp(7)));

        let Some(SessionWork::Update { events, .. }) = sessions.take_work(id) else {
            panic!("an update");
        };
        let kept: Vec<(UiEvent, Option<u64>)> = events
            .into_iter()
            .map(|queued| {
                (
                    queued.event.into_ui().expect("a launcher event"),
                    queued.stamp.map(|stamp| stamp.value),
                )
            })
            .collect();
        assert_eq!(kept, [(query("ab"), Some(4)), (tick("t"), Some(9))]);
    }

    #[test]
    fn nine_sessions_refuse_the_ninth_open() {
        let mut sessions = Sessions::default();
        for id in 1..=MAX_SESSIONS as u64 {
            sessions
                .open(SessionId(id), request(), quiet())
                .expect("opens");
            let work = sessions.take_work(SessionId(id)).expect("the open");
            sessions.finish(SessionId(id), &work, Ok(Some(ok())), false);
            // Closing, its close call not run yet: still counted.
            sessions.close(SessionId(id));
        }

        assert_eq!(
            sessions.open(SessionId(9), request(), quiet()),
            Err(OpenRefused::TooMany(MAX_SESSIONS))
        );
    }

    #[test]
    fn a_second_launcher_session_of_one_gadget_is_refused_while_the_first_lives() {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        assert_eq!(
            sessions.open(SessionId(2), request(), quiet()),
            Err(OpenRefused::AlreadyOpen),
            "while opening"
        );
        let work = sessions.take_work(SessionId(1)).expect("the open");
        assert_eq!(
            sessions.open(SessionId(2), request(), quiet()),
            Err(OpenRefused::AlreadyOpen),
            "while its open runs"
        );
        sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
        sessions.close(SessionId(1));
        sessions
            .open(SessionId(2), request(), quiet())
            .expect("the first one is closing");
    }

    #[test]
    fn a_closed_session_takes_no_event() {
        let mut sessions = one_open();
        sessions.close(SessionId(1));
        assert_eq!(sessions.send(SessionId(1), query("a"), None), None);
        assert_eq!(sessions.send(SessionId(5), query("a"), None), None);
    }

    // ----- action tables ------------------------------------------------

    use std::sync::Arc;

    /// A view with an inline, an item with two slots and an empty state
    /// with an action. `tag` goes into every command, so trees of two
    /// gadgets tell their commands apart.
    fn tree(tag: &str) -> Arc<ValidView<EntryIcon>> {
        use torchsnap_gadget_ui::ui;
        let node: ui::Node<String> = ui::vstack()
            .child(
                ui::inline("result", "4", ui::text("4"))
                    .primary("Copy", format!("{tag}:copy-result")),
            )
            .child(
                ui::list("History")
                    .item(
                        ui::item("h1", "2+2")
                            .primary("Copy", format!("{tag}:copy-h1"))
                            .open_settings(torchsnap_gadget_ui::Action::new(format!(
                                "{tag}:settings"
                            ))),
                    )
                    .empty(ui::empty("Nothing").action("Help", format!("{tag}:help"))),
            )
            .into();
        Arc::new(
            node.validate_view_with(|message| Ok(message.clone()))
                .expect("a valid view")
                .value
                .map_icons(&mut |_| None),
        )
    }

    fn valid(tag: &str) -> SessionOutcome {
        SessionOutcome {
            reply: Ok(SessionReply {
                tree: TreeReply::Valid(tree(tag)),
                effects: Vec::new(),
                subscriptions: Vec::new(),
                ..SessionReply::default()
            }),
            wake_gadget: false,
        }
    }

    fn stamp(value: u64) -> UserStamp {
        UserStamp {
            value,
            user_event_at: std::time::Instant::now(),
        }
    }

    /// Session 1 open with the first tree of `tag` as version 1.
    fn with_tree(tag: &str) -> Sessions {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        let work = sessions.take_work(SessionId(1)).expect("the open");
        sessions.finish(SessionId(1), &work, Ok(Some(valid(tag))), false);
        sessions
    }

    /// Run one update of session 1 that answers with a new tree.
    fn next_tree(sessions: &mut Sessions, tag: &str) {
        sessions.send(SessionId(1), query("x"), None);
        let work = sessions.take_work(SessionId(1)).expect("an update");
        sessions.finish(SessionId(1), &work, Ok(Some(valid(tag))), false);
    }

    fn paths() -> (String, String, String) {
        let tree = tree("a");
        let collection = tree.collection().expect("a list");
        (
            tree.inline().expect("an inline").path().to_owned(),
            collection.items()[0]
                .item()
                .expect("an item")
                .path()
                .to_owned(),
            collection.empty_path(),
        )
    }

    #[test]
    fn an_activation_queues_the_action_as_a_stamped_barrier() {
        let mut sessions = with_tree("a");
        let (inline, item, _) = paths();

        let activated = sessions
            .activate(SessionId(1), 1, &item, ActionSlot::Primary, stamp(5))
            .expect("the item's action");
        assert_eq!(
            activated,
            Activated {
                view: "list".into(),
                item_key: Some("h1".into()),
                seq: 1
            }
        );
        let inline_run = sessions
            .activate(SessionId(1), 1, &inline, ActionSlot::Primary, stamp(6))
            .expect("the inline's action");
        assert_eq!(inline_run.item_key, None);

        let Some(SessionWork::Update { events, .. }) = sessions.take_work(SessionId(1)) else {
            panic!("an update");
        };
        let queued: Vec<(UiEvent, Option<u64>)> = events
            .into_iter()
            .map(|queued| {
                (
                    queued.event.into_ui().expect("a launcher event"),
                    queued.stamp.map(|stamp| stamp.value),
                )
            })
            .collect();
        assert_eq!(
            queued,
            [
                (UiEvent::Action("a:copy-h1".into()), Some(5)),
                (UiEvent::Action("a:copy-result".into()), Some(6))
            ]
        );
    }

    #[test]
    fn the_empty_state_action_runs_at_its_path() {
        let mut sessions = with_tree("a");
        let (_, _, empty) = paths();

        let activated = sessions
            .activate(SessionId(1), 1, &empty, ActionSlot::Primary, stamp(1))
            .expect("the empty state's action");
        assert_eq!(activated.item_key, None);
    }

    #[test]
    fn an_activation_of_a_version_no_longer_held_is_dropped() {
        let mut sessions = with_tree("a");
        next_tree(&mut sessions, "b");
        sessions.report_painted(SessionId(1), 2);
        let (_, item, _) = paths();

        assert_eq!(
            sessions.activate(SessionId(1), 1, &item, ActionSlot::Primary, stamp(1)),
            None
        );
        assert!(
            sessions
                .activate(SessionId(1), 2, &item, ActionSlot::Primary, stamp(2))
                .is_some()
        );
        assert_eq!(
            sessions.activate(SessionId(1), 3, &item, ActionSlot::Primary, stamp(3)),
            None,
            "a version not sent yet"
        );
    }

    #[test]
    fn a_burst_of_trees_before_a_paint_keeps_the_painted_table() {
        let mut sessions = with_tree("a");
        sessions.report_painted(SessionId(1), 1);
        for _ in 0..10 {
            next_tree(&mut sessions, "b");
        }
        let (_, item, _) = paths();

        assert!(
            sessions
                .activate(SessionId(1), 1, &item, ActionSlot::Primary, stamp(1))
                .is_some(),
            "the painted version stays"
        );
        assert!(
            sessions
                .activate(SessionId(1), 11, &item, ActionSlot::Primary, stamp(2))
                .is_some(),
            "the newest stays"
        );
        assert_eq!(
            sessions.activate(SessionId(1), 2, &item, ActionSlot::Primary, stamp(3)),
            None,
            "the oldest unpainted one went"
        );
        let held = sessions.slots[&SessionId(1)].tables.versions.len();
        assert_eq!(held, MAX_TABLES);
    }

    #[test]
    fn an_activation_of_a_closed_or_opening_session_is_dropped() {
        let (_, item, _) = paths();
        let mut sessions = with_tree("a");
        sessions.close(SessionId(1));
        assert_eq!(
            sessions.activate(SessionId(1), 1, &item, ActionSlot::Primary, stamp(1)),
            None
        );

        let mut opening = Sessions::default();
        opening
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        assert_eq!(
            opening.activate(SessionId(1), 1, &item, ActionSlot::Primary, stamp(1)),
            None
        );
    }

    #[test]
    fn an_activation_of_an_absent_path_or_slot_is_dropped() {
        let mut sessions = with_tree("a");
        let (inline, item, _) = paths();

        assert_eq!(
            sessions.activate(SessionId(1), 1, "/nowhere", ActionSlot::Primary, stamp(1)),
            None
        );
        assert_eq!(
            sessions.activate(SessionId(1), 1, &inline, ActionSlot::Delete, stamp(1)),
            None,
            "the inline has no delete action"
        );
        assert_eq!(
            sessions.activate(SessionId(7), 1, &item, ActionSlot::Primary, stamp(1)),
            None,
            "a made-up session"
        );
    }

    #[test]
    fn two_gadgets_with_the_same_path_run_their_own_commands() {
        let (_, item, _) = paths();
        let mut first = with_tree("first");
        let mut second = with_tree("second");
        first.activate(SessionId(1), 1, &item, ActionSlot::Primary, stamp(1));
        second.activate(SessionId(1), 1, &item, ActionSlot::Primary, stamp(1));

        let command = |sessions: &mut Sessions| match sessions.take_work(SessionId(1)) {
            Some(SessionWork::Update { events, .. }) => {
                events[0].event.clone().into_ui().expect("a launcher event")
            }
            other => panic!("an update, got {other:?}"),
        };
        assert_eq!(command(&mut first), UiEvent::Action("first:copy-h1".into()));
        assert_eq!(
            command(&mut second),
            UiEvent::Action("second:copy-h1".into())
        );
    }

    /// The `gadget_initiated` of the message a finished call publishes.
    fn initiated(sessions: &mut Sessions, events: Vec<(UiEvent, Option<UserStamp>)>) -> bool {
        for (event, stamp) in events {
            sessions.send(SessionId(1), event, stamp);
        }
        let work = sessions.take_work(SessionId(1)).expect("an update");
        let finished = sessions.finish(SessionId(1), &work, Ok(Some(valid("a"))), false);
        match finished.message {
            Some((
                _,
                ViewMessage::Update {
                    gadget_initiated, ..
                },
            )) => gadget_initiated,
            other => panic!("an update, got {other:?}"),
        }
    }

    fn selected(key: &str) -> UiEvent {
        UiEvent::Selected(Some(key.into()))
    }

    #[test]
    fn a_call_is_the_gadgets_own_when_its_batch_holds_an_event_no_user_input_caused() {
        let mut sessions = with_tree("a");
        let setting = UiEvent::Setting {
            key: "units".into(),
            value: "\"metric\"".into(),
        };
        let cases = [
            (query("a"), Some(stamp(1)), false, "typing"),
            (query("b"), None, true, "a set-query echo"),
            (selected("h1"), Some(stamp(2)), false, "the user's move"),
            (
                selected("h2"),
                None,
                false,
                "the launcher's report of a move",
            ),
            (
                UiEvent::Action("x".into()),
                Some(stamp(3)),
                false,
                "an action",
            ),
            (tick("t"), None, true, "a timer"),
            (setting, None, true, "a setting change"),
            (UiEvent::Message("synced".into()), None, true, "a notify"),
        ];
        for (event, stamp, expected, what) in cases {
            assert_eq!(
                initiated(&mut sessions, vec![(event, stamp)]),
                expected,
                "{what}"
            );
        }
    }

    #[test]
    fn a_completion_takes_no_seq_and_lends_the_call_its_stamp() {
        let mut sessions = with_tree("a");
        let inherited = stamp(5);
        assert!(sessions.completed(SessionId(1), 7, Some(inherited)));

        let work = sessions.take_work(SessionId(1)).expect("an update");
        let SessionWork::Update { events, .. } = &work else {
            panic!("an update, got {work:?}");
        };
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].seq, events[0].stamp), (0, Some(inherited)));
        let finished = sessions.finish(SessionId(1), &work, Ok(Some(valid("b"))), false);
        match finished.message {
            Some((
                _,
                ViewMessage::Update {
                    covered,
                    stamp: told,
                    ..
                },
            )) => {
                assert_eq!(covered, 0);
                assert_eq!(
                    told,
                    Some(inherited),
                    "the call carries the inherited stamp"
                );
            }
            other => panic!("an update, got {other:?}"),
        }
    }

    /// The `gadget_initiated` of the message a call publishes that holds
    /// only a completion carrying `inherited`.
    fn completion_initiated(inherited: Option<UserStamp>) -> bool {
        let mut sessions = with_tree("a");
        assert!(sessions.completed(SessionId(1), 7, inherited));
        let work = sessions.take_work(SessionId(1)).expect("an update");
        let finished = sessions.finish(SessionId(1), &work, Ok(Some(valid("b"))), false);
        match finished.message {
            Some((
                _,
                ViewMessage::Update {
                    gadget_initiated, ..
                },
            )) => gadget_initiated,
            other => panic!("an update, got {other:?}"),
        }
    }

    #[test]
    fn a_stamped_completion_is_the_users_change_not_the_gadgets() {
        assert!(!completion_initiated(Some(stamp(5))));
    }

    #[test]
    fn an_unstamped_completion_is_the_gadgets_own_change() {
        assert!(completion_initiated(None));
    }

    #[test]
    fn a_completion_is_a_barrier_for_the_coalescing_of_queries() {
        let mut sessions = one_open();
        sessions.send(SessionId(1), query("a"), None);
        assert!(sessions.completed(SessionId(1), 7, None));
        sessions.send(SessionId(1), query("b"), None);

        let Some(SessionWork::Update { events, .. }) = sessions.take_work(SessionId(1)) else {
            panic!("an update");
        };

        let seen: Vec<(QueuedEvent, u64)> = events
            .into_iter()
            .map(|queued| (queued.event, queued.seq))
            .collect();
        assert_eq!(
            seen,
            [
                (QueuedEvent::Ui(query("a")), 1),
                (QueuedEvent::Completed(7), 0),
                (QueuedEvent::Ui(query("b")), 2)
            ]
        );
    }

    #[test]
    fn a_session_takes_a_completion_while_it_opens_runs_or_is_open_and_not_after() {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        assert!(sessions.completed(SessionId(1), 1, None), "opening");
        let work = sessions.take_work(SessionId(1)).expect("the open");
        assert!(sessions.completed(SessionId(1), 2, None), "the open runs");
        sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
        assert!(sessions.completed(SessionId(1), 3, None), "open");

        sessions.close(SessionId(1));

        assert!(!sessions.completed(SessionId(1), 4, None), "closing");
        assert!(!sessions.completed(SessionId(2), 5, None), "unknown");
    }

    #[test]
    fn a_batch_that_mixes_the_users_events_with_the_gadgets_is_the_gadgets() {
        let mut sessions = with_tree("a");
        assert!(initiated(
            &mut sessions,
            vec![(selected("h1"), Some(stamp(1))), (tick("t"), None)]
        ));
        assert!(initiated(
            &mut sessions,
            vec![
                (query("a"), Some(stamp(2))),
                (UiEvent::Message("m".into()), None)
            ]
        ));
    }

    #[test]
    fn an_echo_that_replaces_the_users_query_makes_the_call_the_gadgets() {
        let mut sessions = with_tree("a");
        assert!(initiated(
            &mut sessions,
            vec![(query("a"), Some(stamp(1))), (query("b"), None)]
        ));
        // The other way round the user's text replaces the echo, which
        // still came from the gadget.
        assert!(initiated(
            &mut sessions,
            vec![(query("c"), None), (query("d"), Some(stamp(2)))]
        ));
    }

    #[test]
    fn a_native_task_done_joins_the_session_as_a_barrier_of_the_hosts_without_a_stamp() {
        let mut sessions = one_open();
        sessions.send(SessionId(1), query("a"), None);
        assert!(sessions.task_done(SessionId(1), 5));
        sessions.send(SessionId(1), query("b"), None);

        let Some(SessionWork::Update { events, .. }) = sessions.take_work(SessionId(1)) else {
            panic!("an update");
        };

        let seen: Vec<(QueuedEvent, Option<UserStamp>, u64)> = events
            .into_iter()
            .map(|queued| (queued.event, queued.stamp, queued.seq))
            .collect();
        assert_eq!(
            seen,
            [
                (QueuedEvent::Ui(query("a")), None, 1),
                (QueuedEvent::TaskDone(5), None, 0),
                (QueuedEvent::Ui(query("b")), None, 2)
            ]
        );
    }

    #[test]
    fn a_native_task_done_is_the_gadgets_own_change() {
        let mut sessions = with_tree("a");
        assert!(sessions.task_done(SessionId(1), 5));
        let work = sessions.take_work(SessionId(1)).expect("an update");
        let finished = sessions.finish(SessionId(1), &work, Ok(Some(valid("b"))), false);
        let Some((
            _,
            ViewMessage::Update {
                gadget_initiated, ..
            },
        )) = finished.message
        else {
            panic!("an update");
        };
        assert!(gadget_initiated);
    }

    #[test]
    fn a_session_takes_a_task_event_only_while_it_lives() {
        let mut sessions = one_open();
        assert!(sessions.task_done(SessionId(1), 1));
        sessions.close(SessionId(1));

        assert!(!sessions.task_done(SessionId(1), 2), "closing");
        assert!(!sessions.task_done(SessionId(9), 3), "unknown");
    }

    #[test]
    fn a_task_that_panics_ends_an_open_session_as_a_host_panic_does() {
        let mut sessions = one_open();
        sessions.send(SessionId(1), query("a"), None);

        let Some((_, ViewMessage::Ended { session, reason })) = sessions.task_failed(SessionId(1))
        else {
            panic!("the session ended");
        };

        assert_eq!((session, reason), (SessionId(1), EndReason::Failed));
        assert!(
            !sessions.task_done(SessionId(1), 1),
            "it takes no event any more"
        );
        assert_eq!(
            sessions.take_marks(),
            [Mark::Closed(SessionId(1))],
            "the target hears the session ended"
        );
        assert!(matches!(
            sessions.take_work(SessionId(1)),
            Some(SessionWork::Close)
        ));
    }

    #[test]
    fn a_task_that_panics_while_the_open_runs_ends_the_session_when_the_open_returns() {
        let mut sessions = Sessions::default();
        let (sink, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        sessions.open(SessionId(1), request(), sink).expect("opens");
        let work = sessions.take_work(SessionId(1)).expect("the open");

        assert!(
            sessions.task_failed(SessionId(1)).is_none(),
            "the open is in the guest"
        );
        let finished = sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);

        let Some((_, ViewMessage::Ended { reason, .. })) = finished.message else {
            panic!("the session ended, got {:?}", finished.message);
        };
        assert_eq!(reason, EndReason::Failed);
        assert!(receiver.try_recv().is_err(), "the lane sends the message");
        assert!(matches!(
            sessions.take_work(SessionId(1)),
            Some(SessionWork::Close)
        ));
    }

    #[test]
    fn a_task_panic_of_a_closing_or_unknown_session_changes_nothing() {
        let mut sessions = one_open();
        sessions.close(SessionId(1));
        sessions.take_marks();

        assert!(sessions.task_failed(SessionId(1)).is_none());
        assert!(sessions.task_failed(SessionId(9)).is_none());
        assert!(sessions.take_marks().is_empty());
    }

    #[test]
    fn no_open_is_the_gadgets_own_change() {
        for (rebuild, stamped) in [(false, true), (false, false), (true, false)] {
            let mut sessions = Sessions::default();
            let mut open = request();
            open.rebuild = rebuild;
            open.stamp = stamped.then(|| stamp(1));
            sessions.open(SessionId(1), open, quiet()).expect("opens");
            let work = sessions.take_work(SessionId(1)).expect("the open");
            let finished = sessions.finish(SessionId(1), &work, Ok(Some(valid("a"))), false);
            let Some((
                _,
                ViewMessage::Update {
                    gadget_initiated,
                    entry,
                    ..
                },
            )) = finished.message
            else {
                panic!("an update");
            };
            assert!(!gadget_initiated, "rebuild {rebuild}, stamped {stamped}");
            assert_eq!(
                entry,
                if rebuild {
                    UpdateEntry::Rebuild
                } else {
                    UpdateEntry::OpenUser
                }
            );
        }
    }

    // ---- footer lines ----

    fn update_saying(session: u64, failed: Option<&str>, messages: &[&str]) -> ViewMessage {
        ViewMessage::Update {
            session: SessionId(session),
            version: 1,
            tree: None,
            refused: None,
            failed: failed.map(str::to_owned),
            subscribes_selection: false,
            covered: 0,
            effects: messages
                .iter()
                .map(|text| Effect::ShowMessage((*text).to_owned()))
                .chain([Effect::CloseView])
                .collect(),
            stamp: None,
            entry: UpdateEntry::Update,
            gadget_initiated: false,
            images: ViewImages::default(),
            markdown: ViewMarkdown::default(),
        }
    }

    fn lines(message: &ViewMessage) -> (Option<String>, Vec<String>, usize) {
        let ViewMessage::Update {
            failed, effects, ..
        } = message
        else {
            panic!("an update");
        };
        let shown = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::ShowMessage(text) => Some(text.clone()),
                _ => None,
            })
            .collect();
        (failed.clone(), shown, effects.len())
    }

    #[test]
    fn a_session_earns_one_footer_line_per_note_window() {
        let clock = crate::wasm::runtime::clock::FakeClock::new();
        let notes =
            GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::wasm::runtime::clock::Clock>);

        let mut first = update_saying(1, None, &["saved", "and again"]);
        limit_lines(&notes, &mut HeldLines::default(), clock.now(), &mut first);
        assert_eq!(
            lines(&first),
            (None, vec!["saved".to_owned()], 2),
            "the second message of the window goes, the close stays"
        );

        let mut failed = update_saying(1, Some("no disk"), &[]);
        limit_lines(&notes, &mut HeldLines::default(), clock.now(), &mut failed);
        assert_eq!(lines(&failed), (None, Vec::new(), 1), "held back");

        let mut other = update_saying(2, Some("no disk"), &[]);
        limit_lines(&notes, &mut HeldLines::default(), clock.now(), &mut other);
        assert_eq!(
            lines(&other).0.as_deref(),
            Some("no disk"),
            "another session has a window of its own"
        );

        clock.advance(crate::gadget_notes::NOTE_WINDOW);
        let mut later = update_saying(1, Some("no disk"), &["later"]);
        limit_lines(&notes, &mut HeldLines::default(), clock.now(), &mut later);
        assert_eq!(
            lines(&later),
            (Some("no disk".to_owned()), Vec::new(), 1),
            "the failure takes the new window first"
        );
    }

    /// A view that talks on every keystroke gets one record per window,
    /// not one per held line; the lines held after it are counted into the
    /// next record.
    #[test]
    fn held_back_lines_are_recorded_once_per_window() {
        let clock = crate::wasm::runtime::clock::FakeClock::new();
        let notes =
            GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::wasm::runtime::clock::Clock>);
        let mut held = HeldLines::default();

        let mut first = update_saying(1, None, &["one", "two", "three"]);
        let recorded = limit_lines(&notes, &mut held, clock.now(), &mut first);
        assert_eq!(
            recorded.as_deref(),
            Some("Held back a view's footer line (one per 2 s): two")
        );

        clock.advance(crate::gadget_notes::NOTE_WINDOW);
        let mut later = update_saying(1, None, &["four", "five"]);
        let recorded = limit_lines(&notes, &mut held, clock.now(), &mut later);
        assert_eq!(
            recorded.as_deref(),
            Some(
                "Held back a view's footer line (one per 2 s): five; \
                 1 more held back since the last record"
            )
        );
    }

    /// Lines held after the last record of a burst are named when the
    /// session ends, and the session leaves the table.
    #[test]
    fn the_lines_held_since_the_last_record_are_named_when_the_session_ends() {
        let clock = crate::wasm::runtime::clock::FakeClock::new();
        let notes =
            GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::wasm::runtime::clock::Clock>);
        let mut held = HeldLines::default();
        let mut burst = update_saying(1, None, &["one", "two", "three", "four"]);
        limit_lines(&notes, &mut held, clock.now(), &mut burst);

        let ended = held.end(SessionId(1));

        assert_eq!(
            ended.as_deref(),
            Some("2 more footer lines of a view were held back before it ended")
        );
        assert_eq!(held.end(SessionId(1)), None, "the session left the table");
    }

    #[test]
    fn a_session_that_held_nothing_since_its_record_ends_without_one() {
        let clock = crate::wasm::runtime::clock::FakeClock::new();
        let notes =
            GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::wasm::runtime::clock::Clock>);
        let mut held = HeldLines::default();
        let mut burst = update_saying(1, None, &["one", "two"]);
        limit_lines(&notes, &mut held, clock.now(), &mut burst);

        assert_eq!(held.end(SessionId(1)), None);
    }

    #[test]
    fn a_held_back_failure_line_writes_no_record() {
        let clock = crate::wasm::runtime::clock::FakeClock::new();
        let notes =
            GadgetNotes::new(Arc::clone(&clock) as Arc<dyn crate::wasm::runtime::clock::Clock>);
        let mut held = HeldLines::default();
        let mut shown = update_saying(1, None, &["saved"]);
        limit_lines(&notes, &mut held, clock.now(), &mut shown);

        let mut failed = update_saying(1, Some("no disk"), &[]);
        let recorded = limit_lines(&notes, &mut held, clock.now(), &mut failed);

        assert_eq!(recorded, None, "the failed call wrote its own record");
    }

    // ----- the collection window ------------------------------------------

    use crate::views::{CollectionWindow, HostView};

    fn window(start: u32, count: u32) -> CollectionWindow {
        CollectionWindow {
            start,
            count,
            selected: None,
            visible: start..start + count.min(8),
        }
    }

    /// A valid view holding `delivered` items from `offset` of a list of
    /// `total`, written by hand as a window would arrive.
    fn window_tree(total: u32, offset: u32, delivered: u32) -> Arc<ValidView<EntryIcon>> {
        use torchsnap_gadget_ui::wire::{WireNode, WireTree};
        use torchsnap_gadget_ui::{Prop, Value};
        let mut nodes = vec![WireNode {
            kind: "ts.collection".into(),
            key: None,
            props: vec![
                Prop::new("label", Value::Text("Letters".into())),
                Prop::new("total", Value::Int(total.into())),
                Prop::new("offset", Value::Int(offset.into())),
            ],
            children: (1..=delivered).collect(),
        }];
        for index in offset..offset + delivered {
            nodes.push(WireNode {
                kind: "ts.item".into(),
                key: Some(format!("l{index}")),
                props: vec![Prop::new("title", Value::Text(format!("l{index}")))],
                children: Vec::new(),
            });
        }
        let wire = WireTree {
            nodes,
            props: Vec::new(),
        };
        Arc::new(
            torchsnap_gadget_ui::model::validate_view(
                &wire,
                &torchsnap_gadget_ui::model::Caps::HOST,
            )
            .expect("a valid window")
            .value
            .map_icons(&mut |_| None),
        )
    }

    fn reply_with(tree: Arc<ValidView<EntryIcon>>) -> SessionOutcome {
        SessionOutcome {
            reply: Ok(SessionReply {
                tree: TreeReply::Valid(tree),
                effects: Vec::new(),
                subscriptions: Vec::new(),
                ..SessionReply::default()
            }),
            wake_gadget: false,
        }
    }

    /// Take session 1's update and return what it tells the view.
    fn take_host(sessions: &mut Sessions) -> (Vec<UiEvent>, HostView, SessionWork) {
        match sessions.take_work(SessionId(1)) {
            Some(work @ SessionWork::Update { .. }) => {
                let SessionWork::Update { events, host, .. } = &work else {
                    unreachable!("matched above");
                };
                let events = events
                    .iter()
                    .filter_map(|queued| queued.event.clone().into_ui())
                    .collect();
                let host = host.clone();
                (events, host, work)
            }
            other => panic!("expected an update, got {other:?}"),
        }
    }

    #[test]
    fn a_window_ask_is_work_of_its_own_and_rides_on_the_update() {
        let mut sessions = one_open();
        assert!(sessions.want_window(SessionId(1), window(5_000, 60)));
        let (events, host, _) = take_host(&mut sessions);
        assert!(events.is_empty(), "a call without events");
        assert_eq!(host.window, Some(window(5_000, 60)));
    }

    #[test]
    fn every_later_update_carries_the_current_window() {
        let mut sessions = one_open();
        sessions.want_window(SessionId(1), window(5_000, 60));
        let (_, _, work) = take_host(&mut sessions);
        sessions.finish(
            SessionId(1),
            &work,
            Ok(Some(reply_with(window_tree(10_000, 5_000, 60)))),
            false,
        );
        sessions.send(SessionId(1), tick("t"), None);
        let (events, host, _) = take_host(&mut sessions);
        assert_eq!(events, [tick("t")]);
        assert_eq!(host.window.map(|window| window.start), Some(5_000));
    }

    #[test]
    fn an_ask_for_the_window_last_sent_is_no_work_but_its_selection_rides_on() {
        let mut sessions = one_open();
        sessions.want_window(SessionId(1), window(5_000, 60));
        let (_, _, work) = take_host(&mut sessions);
        sessions.finish(
            SessionId(1),
            &work,
            Ok(Some(reply_with(window_tree(10_000, 5_000, 60)))),
            false,
        );
        let mut selected = window(5_000, 60);
        selected.selected = Some("l5010".into());
        assert!(!sessions.want_window(SessionId(1), selected.clone()));
        assert!(sessions.take_work(SessionId(1)).is_none());

        sessions.send(SessionId(1), tick("t"), None);
        let (_, host, _) = take_host(&mut sessions);
        assert_eq!(host.window, Some(selected));
    }

    #[test]
    fn a_query_in_the_batch_drops_the_window_and_judges_nothing() {
        let mut sessions = one_open();
        sessions.send(SessionId(1), query("l"), None);
        assert!(sessions.want_window(SessionId(1), window(3_000, 60)));
        let (_, host, work) = take_host(&mut sessions);
        assert_eq!(host.window, None, "a new query starts at the top");
        let finished = sessions.finish(
            SessionId(1),
            &work,
            Ok(Some(reply_with(window_tree(10, 0, 10)))),
            false,
        );
        assert!(finished.warnings.is_empty(), "{:?}", finished.warnings);
        assert!(
            sessions.want_window(SessionId(1), window(3_000, 60)),
            "the ask came before the query's tree, so it counts later"
        );
    }

    #[test]
    fn a_lines_text_is_cleaned_and_other_messages_pass_untouched() {
        let notes = GadgetNotes::new(crate::wasm::runtime::clock::FakeClock::new());
        let mut message = update_saying(1, None, &["two\u{202e}words"]);
        limit_lines(
            &notes,
            &mut HeldLines::default(),
            std::time::Instant::now(),
            &mut message,
        );
        assert_eq!(lines(&message).1, ["twowords"], "the bidi control goes");

        let mut ended = ViewMessage::Ended {
            session: SessionId(1),
            reason: EndReason::Failed,
        };
        limit_lines(
            &notes,
            &mut HeldLines::default(),
            std::time::Instant::now(),
            &mut ended,
        );
        assert!(matches!(ended, ViewMessage::Ended { .. }));
    }

    #[test]
    fn a_window_that_came_back_short_is_not_asked_again() {
        let mut sessions = one_open();
        sessions.want_window(SessionId(1), window(0, 210));
        let (_, _, work) = take_host(&mut sessions);
        sessions.finish(
            SessionId(1),
            &work,
            Ok(Some(reply_with(window_tree(1_000, 0, 100)))),
            false,
        );
        assert!(!sessions.want_window(SessionId(1), window(0, 210)));
        assert!(
            sessions.want_window(SessionId(1), window(100, 210)),
            "the next ask starts after what came"
        );
    }

    #[test]
    fn an_empty_window_writes_one_cut_record_per_query() {
        let empty = |sessions: &mut Sessions, start: u32| {
            sessions.want_window(SessionId(1), window(start, 50));
            let (_, _, work) = take_host(sessions);
            sessions
                .finish(
                    SessionId(1),
                    &work,
                    Ok(Some(reply_with(window_tree(1_000, start, 0)))),
                    false,
                )
                .warnings
        };
        let mut sessions = one_open();
        let first = empty(&mut sessions, 0);
        assert_eq!(first.len(), 1, "{first:?}");
        assert!(first[0].contains("came back empty"), "{}", first[0]);
        assert!(empty(&mut sessions, 50).is_empty(), "once per query");

        sessions.send(SessionId(1), query("x"), None);
        let (_, _, work) = take_host(&mut sessions);
        sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
        assert_eq!(empty(&mut sessions, 100).len(), 1, "a new query logs again");
    }

    #[test]
    fn the_end_of_the_list_and_an_empty_list_are_not_short() {
        let mut sessions = one_open();
        sessions.want_window(SessionId(1), window(9_990, 50));
        let (_, _, work) = take_host(&mut sessions);
        let finished = sessions.finish(
            SessionId(1),
            &work,
            Ok(Some(reply_with(window_tree(10_000, 9_990, 10)))),
            false,
        );
        assert!(finished.warnings.is_empty());
        sessions.send(SessionId(1), tick("t"), None);
        let (_, host, work) = take_host(&mut sessions);
        assert_eq!(host.window.map(|window| window.start), Some(9_990));
        let empty = sessions.finish(
            SessionId(1),
            &work,
            Ok(Some(reply_with(window_tree(0, 0, 0)))),
            false,
        );
        assert!(empty.warnings.is_empty(), "nothing was expected");
    }

    #[test]
    fn a_tree_at_another_offset_is_not_judged_against_the_ask() {
        let mut sessions = one_open();
        sessions.want_window(SessionId(1), window(5_000, 60));
        let (_, _, work) = take_host(&mut sessions);
        let finished = sessions.finish(
            SessionId(1),
            &work,
            Ok(Some(reply_with(window_tree(10_000, 0, 0)))),
            false,
        );
        assert!(finished.warnings.is_empty());
        assert!(
            !sessions.want_window(SessionId(1), window(5_000, 60)),
            "sent"
        );
    }

    #[test]
    fn a_failed_call_asks_nothing_more_and_the_same_ask_runs_again() {
        let mut sessions = one_open();
        sessions.want_window(SessionId(1), window(5_000, 60));
        let (_, _, work) = take_host(&mut sessions);
        let failed = SessionOutcome {
            reply: Err("the view failed".into()),
            wake_gadget: false,
        };
        sessions.finish(SessionId(1), &work, Ok(Some(failed)), false);
        assert!(
            sessions.take_work(SessionId(1)).is_none(),
            "a failing view is not called again and again"
        );
        assert!(sessions.want_window(SessionId(1), window(5_000, 60)));
    }

    #[test]
    fn a_window_ask_needs_an_open_session() {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        assert!(
            !sessions.want_window(SessionId(1), window(0, 50)),
            "opening"
        );
        let work = sessions.take_work(SessionId(1)).expect("the open");
        assert!(
            !sessions.want_window(SessionId(1), window(0, 50)),
            "running"
        );
        sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
        sessions.close(SessionId(1));
        assert!(
            !sessions.want_window(SessionId(1), window(0, 50)),
            "closing"
        );
        assert!(
            !sessions.want_window(SessionId(7), window(0, 50)),
            "unknown"
        );
    }

    #[test]
    fn the_remembered_key_rides_on_the_open() {
        let mut sessions = Sessions::default();
        let mut open = request();
        open.remembered = Some("l7000".into());
        sessions.open(SessionId(1), open, quiet()).expect("opens");
        let Some(SessionWork::Open(request)) = sessions.take_work(SessionId(1)) else {
            panic!("the open");
        };
        assert_eq!(request.remembered.as_deref(), Some("l7000"));
    }

    // ----- the image store -------------------------------------------------

    use crate::views::StoreKey;

    /// A valid view showing one image per key.
    fn picture_tree(keys: &[&str]) -> Arc<ValidView<EntryIcon>> {
        use torchsnap_gadget_ui::ui;
        let mut stack = ui::vstack::<String>();
        for key in keys {
            stack = stack.child(ui::image(ui::ImageRef::key(*key), ui::Alt::decorative()));
        }
        let node: ui::Node<String> = stack.into();
        Arc::new(
            node.validate_view_with(|message| Ok(message.clone()))
                .expect("a valid view")
                .value
                .map_icons(&mut |_| None),
        )
    }

    fn named(keys: &[&str]) -> HashSet<StoreKey> {
        keys.iter()
            .map(|key| StoreKey::Bytes((*key).into()))
            .collect()
    }

    /// A reply with a tree naming `keys` (or no tree), bringing `images`.
    fn pictures(tree_keys: Option<&[&str]>, images: Vec<(&str, Arc<[u8]>)>) -> SessionOutcome {
        SessionOutcome {
            reply: Ok(SessionReply {
                tree: match tree_keys {
                    Some(keys) => TreeReply::Valid(picture_tree(keys)),
                    None => TreeReply::Same,
                },
                images: images
                    .into_iter()
                    .map(|(key, bytes)| (StoreKey::Bytes(key.into()), bytes))
                    .collect(),
                named_images: tree_keys.map(named),
                ..SessionReply::default()
            }),
            wake_gadget: false,
        }
    }

    fn mib(count: usize) -> Arc<[u8]> {
        Arc::from(vec![1u8; count * 1024 * 1024])
    }

    /// Run one update of session 1 with `outcome`; its message's images.
    fn images_after(sessions: &mut Sessions, outcome: SessionOutcome) -> crate::views::ViewImages {
        sessions.send(SessionId(1), tick("t"), None);
        let work = sessions.take_work(SessionId(1)).expect("an update");
        match sessions
            .finish(SessionId(1), &work, Ok(Some(outcome)), false)
            .message
        {
            Some((_, ViewMessage::Update { images, .. })) => images,
            other => panic!("an update, got {other:?}"),
        }
    }

    fn keys_of(images: &crate::views::ViewImages) -> Vec<String> {
        let mut keys: Vec<String> = images
            .keys()
            .map(|key| match key {
                StoreKey::Bytes(key) | StoreKey::Asset(key) => key.clone(),
            })
            .collect();
        keys.sort();
        keys
    }

    #[test]
    fn the_bytes_a_tree_names_are_kept_and_published_with_every_update() {
        let mut sessions = one_open();
        let shown = images_after(
            &mut sessions,
            pictures(Some(&["a", "b"]), vec![("a", mib(1)), ("b", mib(1))]),
        );
        assert_eq!(keys_of(&shown), ["a", "b"]);
        let later = images_after(&mut sessions, pictures(None, Vec::new()));
        assert_eq!(keys_of(&later), ["a", "b"], "held across calls");
    }

    #[test]
    fn every_update_hands_on_the_same_bytes_of_a_picture_it_keeps() {
        // The launcher knows a decoded picture by its bytes' allocation, so
        // an unchanged picture must not arrive as new bytes.
        let mut sessions = one_open();
        let first = images_after(&mut sessions, pictures(Some(&["a"]), vec![("a", mib(1))]));
        let later = images_after(&mut sessions, pictures(None, Vec::new()));
        let key = StoreKey::Bytes("a".into());
        assert!(Arc::ptr_eq(&first[&key], &later[&key]));
    }

    #[test]
    fn bytes_of_a_key_no_tree_names_are_dropped() {
        let mut sessions = one_open();
        let shown = images_after(&mut sessions, pictures(Some(&["a"]), vec![("x", mib(1))]));
        assert!(shown.is_empty());
    }

    #[test]
    fn bytes_that_arrive_without_a_new_tree_are_kept_for_the_tree_shown() {
        let mut sessions = one_open();
        images_after(&mut sessions, pictures(Some(&["a"]), Vec::new()));
        let later = images_after(&mut sessions, pictures(None, vec![("a", mib(1))]));
        assert_eq!(keys_of(&later), ["a"]);
    }

    #[test]
    fn the_store_stays_within_the_live_budget_until_a_paint_frees_it() {
        let mut sessions = one_open();
        let four = mib(4);
        let mut last = None;
        for n in 0..20 {
            let key = format!("k{n}");
            last = Some(images_after(
                &mut sessions,
                pictures(Some(&[key.as_str()]), vec![(key.as_str(), four.clone())]),
            ));
        }
        let held = last.expect("twenty updates");
        let bytes: usize = held.values().map(|bytes| bytes.len()).sum();
        assert!(bytes as u64 <= LIVE_IMAGE_BYTES, "{bytes} bytes held");
        assert_eq!(held.len(), 8, "eight keys of 4 MiB fill 32 MiB");
        assert!(
            !held.contains_key(&StoreKey::Bytes("k19".into())),
            "refused"
        );

        // The launcher painted the newest tree: the older keys go, and the
        // refused key becomes missing for the view to send again.
        sessions.report_painted(SessionId(1), 20);
        let (_, host, _) = take_host(&mut sessions);
        assert_eq!(host.images_missing, ["k19"]);
    }

    #[test]
    fn a_paint_drops_bytes_only_older_trees_named() {
        let mut sessions = one_open();
        images_after(&mut sessions, pictures(Some(&["a"]), vec![("a", mib(1))]));
        images_after(&mut sessions, pictures(Some(&["b"]), vec![("b", mib(1))]));
        assert!(!sessions.report_painted(SessionId(1), 1));
        let shown = images_after(&mut sessions, pictures(None, Vec::new()));
        assert_eq!(keys_of(&shown), ["a", "b"], "version 1 is still held");
        sessions.report_painted(SessionId(1), 2);
        let shown = images_after(&mut sessions, pictures(None, Vec::new()));
        assert_eq!(keys_of(&shown), ["b"]);
    }

    #[test]
    fn a_missing_key_waits_for_the_paint_and_is_listed_once() {
        let mut sessions = one_open();
        images_after(
            &mut sessions,
            pictures(Some(&["big"]), vec![("big", mib(4))]),
        );
        // The next tree names eight 4 MiB keys of its own. The old key
        // still counts until the launcher paints the new tree, so the last
        // new key does not fit.
        let keys: Vec<String> = (0..8).map(|n| format!("k{n}")).collect();
        let names: Vec<&str> = keys.iter().map(String::as_str).collect();
        let images = keys.iter().map(|key| (key.as_str(), mib(4))).collect();
        images_after(&mut sessions, pictures(Some(&names), images));
        assert!(
            sessions.take_work(SessionId(1)).is_none(),
            "nothing is listed before the launcher painted the newest tree"
        );
        assert!(
            sessions.report_painted(SessionId(1), 2),
            "the paint makes work"
        );
        let (_, host, work) = take_host(&mut sessions);
        assert_eq!(host.images_missing, ["k7"]);
        sessions.finish(
            SessionId(1),
            &work,
            Ok(Some(pictures(None, Vec::new()))),
            false,
        );
        assert!(sessions.take_work(SessionId(1)).is_none(), "listed once");
    }

    #[test]
    fn a_missing_key_that_cannot_fit_now_makes_no_work() {
        let mut sessions = one_open();
        let keys: Vec<String> = (0..9).map(|n| format!("k{n}")).collect();
        let names: Vec<&str> = keys.iter().map(String::as_str).collect();
        let images = keys.iter().map(|key| (key.as_str(), mib(4))).collect();
        images_after(&mut sessions, pictures(Some(&names), images));
        assert!(
            !sessions.report_painted(SessionId(1), 1),
            "eight keys of the shown tree still fill the budget"
        );
    }

    #[test]
    fn a_bytes_key_and_an_asset_of_the_same_name_are_two_images() {
        let mut sessions = one_open();
        let mut both = HashSet::new();
        both.insert(StoreKey::Bytes("asset:a.png".into()));
        both.insert(StoreKey::Asset("a.png".into()));
        let outcome = SessionOutcome {
            reply: Ok(SessionReply {
                tree: TreeReply::Valid(picture_tree(&["asset:a.png"])),
                images: vec![
                    (
                        StoreKey::Bytes("asset:a.png".into()),
                        Arc::from(&b"bytes"[..]),
                    ),
                    (StoreKey::Asset("a.png".into()), Arc::from(&b"file"[..])),
                ],
                named_images: Some(both),
                ..SessionReply::default()
            }),
            wake_gadget: false,
        };
        let shown = images_after(&mut sessions, outcome);
        assert_eq!(&*shown[&StoreKey::Bytes("asset:a.png".into())], b"bytes");
        assert_eq!(&*shown[&StoreKey::Asset("a.png".into())], b"file");
    }

    #[test]
    fn a_picture_a_newer_tree_names_again_survives_the_paint_of_that_tree() {
        let mut sessions = one_open();
        images_after(&mut sessions, pictures(Some(&["a"]), vec![("a", mib(1))]));
        // Version 2 names the held key and sends no bytes for it.
        images_after(&mut sessions, pictures(Some(&["a"]), Vec::new()));

        sessions.report_painted(SessionId(1), 2);

        let shown = images_after(&mut sessions, pictures(None, Vec::new()));
        assert_eq!(keys_of(&shown), ["a"]);
    }

    #[test]
    fn bytes_sent_again_for_a_held_key_do_not_replace_the_held_ones() {
        let mut sessions = one_open();
        let first = images_after(&mut sessions, pictures(Some(&["a"]), vec![("a", mib(1))]));
        let again = images_after(&mut sessions, pictures(None, vec![("a", mib(1))]));

        let key = StoreKey::Bytes("a".into());
        assert!(Arc::ptr_eq(&first[&key], &again[&key]));
    }

    // ----- phases the table answers nothing in ----------------------------

    /// Whether session 1 is in the phase `test` names.
    fn phase_is(sessions: &Sessions, test: fn(&Phase) -> bool) -> bool {
        test(&sessions.slots[&SessionId(1)].phase)
    }

    #[test]
    fn a_paint_of_an_unknown_session_makes_no_work() {
        let mut sessions = Sessions::default();

        assert!(!sessions.report_painted(SessionId(1), 1));
    }

    #[test]
    fn a_second_close_leaves_a_closing_session_closing_and_tells_nothing() {
        let mut sessions = one_open();
        sessions.close(SessionId(1));
        assert_eq!(sessions.take_marks(), [Mark::Closed(SessionId(1))]);

        sessions.close(SessionId(1));

        assert!(phase_is(&sessions, |phase| matches!(phase, Phase::Closing)));
        assert!(sessions.take_marks().is_empty());
    }

    #[test]
    fn a_close_while_the_close_call_runs_changes_nothing() {
        let mut sessions = one_open();
        sessions.close(SessionId(1));
        sessions.take_marks();
        assert!(matches!(
            sessions.take_work(SessionId(1)),
            Some(SessionWork::Close)
        ));

        sessions.close(SessionId(1));

        assert!(phase_is(&sessions, |phase| matches!(
            phase,
            Phase::CloseRunning
        )));
        assert!(sessions.take_marks().is_empty());
    }

    #[test]
    fn a_second_close_while_the_open_runs_keeps_the_session_closed_while_running() {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        sessions.take_work(SessionId(1)).expect("the open");
        sessions.close(SessionId(1));
        sessions.take_marks();

        sessions.close(SessionId(1));

        assert!(phase_is(&sessions, |phase| matches!(
            phase,
            Phase::ClosedWhileRunning
        )));
        assert!(sessions.take_marks().is_empty());
    }

    #[test]
    fn a_close_of_an_orphaned_session_changes_nothing() {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        sessions.take_work(SessionId(1)).expect("the open");
        sessions.close_all(EndReason::Disabled);
        assert!(phase_is(&sessions, |phase| matches!(
            phase,
            Phase::Orphaned
        )));

        sessions.close(SessionId(1));

        assert!(phase_is(&sessions, |phase| matches!(
            phase,
            Phase::Orphaned
        )));
        assert!(sessions.take_marks().is_empty());
    }

    #[test]
    fn a_notify_to_one_session_reaches_it_while_it_takes_calls_and_not_after() {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        let queued = Notified {
            queued: 1,
            ..Notified::default()
        };
        assert_eq!(
            sessions.notify(Some(SessionId(1)), "opening", false),
            queued,
            "an open that waits for its turn"
        );
        let work = sessions.take_work(SessionId(1)).expect("the open");
        assert_eq!(
            sessions.notify(Some(SessionId(1)), "running", false),
            queued,
            "an open that runs"
        );
        sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);
        assert_eq!(
            sessions.notify(Some(SessionId(1)), "open", false),
            queued,
            "an open session"
        );
        assert_eq!(
            sessions.notify(Some(SessionId(2)), "other", false),
            Notified::default(),
            "another session"
        );

        sessions.close(SessionId(1));

        assert_eq!(
            sessions.notify(Some(SessionId(1)), "closing", false),
            Notified::default()
        );
    }

    #[test]
    fn a_call_that_ends_after_its_slot_left_the_table_reports_nothing_for_a_host_panic() {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        let work = sessions.take_work(SessionId(1)).expect("the open");
        sessions.slots.remove(&SessionId(1));

        let finished = sessions.finish(SessionId(1), &work, Err(()), false);

        assert!(finished.message.is_none());
        assert!(!finished.wake);
        assert!(finished.wake_sessions.is_empty());
        assert!(finished.warnings.is_empty());
    }

    #[test]
    fn a_call_that_ends_after_its_slot_left_the_table_still_passes_on_its_wakes() {
        let mut sessions = Sessions::default();
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        let work = sessions.take_work(SessionId(1)).expect("the open");
        sessions.slots.remove(&SessionId(1));
        let woken: Vec<SessionId> = (2..2 + MOST_WOKEN as u64 + 3).map(SessionId).collect();
        let outcome = SessionOutcome {
            reply: Ok(SessionReply {
                wake: woken.clone(),
                ..SessionReply::default()
            }),
            wake_gadget: true,
        };

        let finished = sessions.finish(SessionId(1), &work, Ok(Some(outcome)), false);

        assert!(finished.message.is_none());
        assert!(finished.wake);
        assert_eq!(finished.wake_sessions, woken[..MOST_WOKEN]);
    }

    #[test]
    fn only_an_open_session_takes_a_woken_mark_or_a_floor_timer() {
        let mut sessions = Sessions::default();
        assert!(!sessions.mark_woken(SessionId(1)), "unknown");
        assert!(!sessions.arm_wake_timer(SessionId(1)), "unknown");
        sessions
            .open(SessionId(1), request(), quiet())
            .expect("opens");
        assert!(!sessions.mark_woken(SessionId(1)), "opening");
        assert!(!sessions.arm_wake_timer(SessionId(1)), "opening");
        let work = sessions.take_work(SessionId(1)).expect("the open");
        sessions.finish(SessionId(1), &work, Ok(Some(ok())), false);

        assert!(sessions.arm_wake_timer(SessionId(1)), "open");
        assert!(
            !sessions.arm_wake_timer(SessionId(1)),
            "one timer runs already"
        );
        assert!(sessions.mark_woken(SessionId(1)), "open");

        sessions.close(SessionId(1));

        assert!(!sessions.mark_woken(SessionId(1)), "closing");
        assert!(!sessions.arm_wake_timer(SessionId(1)), "closing");
    }
}
