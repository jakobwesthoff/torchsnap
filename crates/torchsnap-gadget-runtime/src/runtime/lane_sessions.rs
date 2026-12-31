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
use torchsnap_gadget_ui::Surface;
use torchsnap_gadget_ui::limits::MAX_LIVE_IMAGE_BYTES;
use torchsnap_gadget_ui::link::ValidLink;
use torchsnap_ui_kit::Slot;

use crate::gadget_notes::{GadgetNotes, NOTE_WINDOW};

use crate::subscription_set::{Fire, SubscriptionSet};
use torchsnap_base::recurring::RecurringWork;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::host_api::views::{
    Activated, CallKind, CollectionExcerpt, EndReason, HostView, ImageSource, LinkRefused,
    MAX_SESSIONS, MAX_WOKEN, OpenRefused, OpenView, Picture, QueuedEvent, SessionId,
    SessionOutcome, TreeReply, UiEvent, UiQueued, UpdateEntry, ViewActions, ViewImages,
    ViewMessage, ViewSink, ViewTree, judge_view_effects,
};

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

/// The most tree versions a session keeps the actions of.
const MAX_TABLES: usize = 8;

/// The action tables of the trees the launcher may still activate: the one
/// it painted last and the ones that arrived after it. A table is shared
/// with its tree, so keeping one costs no copy.
#[derive(Debug, Default)]
struct ActionTables {
    versions: VecDeque<(u64, Arc<ViewActions>)>,
    painted: u64,
}

impl ActionTables {
    /// Keep the table of a new version. Over the cap, the painted table
    /// and the newest stay; the oldest unpainted one between them goes.
    fn push(&mut self, version: u64, table: Arc<ViewActions>) {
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

    /// The table of tree `version`, while it is kept.
    fn of(&self, version: u64) -> Option<&ViewActions> {
        self.versions
            .iter()
            .find(|(held, _)| *held == version)
            .map(|(_, table)| &**table)
    }
}

/// What the view of a session listens to.
#[derive(Default)]
struct Subscribed {
    /// Made with the session's first list.
    timers: Option<SubscriptionSet>,
    selection: bool,
    settings: BTreeSet<String>,
}

struct SessionSlot {
    phase: Phase,
    /// The view the session shows.
    view: String,
    /// Where the session is shown.
    surface: Surface,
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
    excerpt: ExcerptState,
    images: ImageStore,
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
/// painted a tree newer than the last one that named it, or when other
/// bytes replace it, so the bytes in all published snapshots together stay
/// within the budget.
#[derive(Debug, Default)]
struct ImageStore {
    entries: HashMap<ImageSource, StoredImage>,
    /// What the newest valid tree names.
    named: HashSet<ImageSource>,
    /// Bytes keys the newest tree names whose bytes reached the host and
    /// did not fit, with their length.
    missing: BTreeMap<String, usize>,
    /// The newest version the launcher painted.
    painted: u64,
}

#[derive(Debug)]
struct StoredImage {
    picture: Picture,
    /// The newest version whose tree names the key.
    last_named: u64,
}

impl ImageStore {
    fn live(&self) -> usize {
        self.entries
            .values()
            .map(|entry| held_bytes(&entry.picture))
            .sum()
    }

    /// Tree `version` names `named`: its keys stay, and a missing key it no
    /// longer names is forgotten.
    fn name(&mut self, named: HashSet<ImageSource>, version: u64) {
        for (key, entry) in &mut self.entries {
            if named.contains(key) {
                entry.last_named = version;
            }
        }
        self.missing
            .retain(|key, _| named.contains(&ImageSource::Key(key.clone())));
        self.named = named;
    }

    /// Keep the bytes the newest tree names while they fit the budget. A
    /// key held keeps its bytes when the call sent equal ones and takes the
    /// new bytes otherwise; the old ones leave the store at once and live on
    /// only in the snapshots that already carry them. A bytes key that does
    /// not fit becomes missing, and a replaced picture that does not fit
    /// goes with it instead of showing stale; a package file that does not
    /// fit shows the placeholder until a later call has room.
    fn admit(&mut self, images: Vec<(ImageSource, Picture)>, version: u64) {
        let budget = MAX_LIVE_IMAGE_BYTES as usize;
        for (key, picture) in images {
            if !self.named.contains(&key) {
                continue;
            }
            if let Some(entry) = self.entries.get_mut(&key) {
                if entry.picture == picture {
                    entry.last_named = entry.last_named.max(version);
                    continue;
                }
                // The new bytes take the place of the old, so only they
                // count against the budget.
                self.entries.remove(&key);
            }
            if self.live() + held_bytes(&picture) > budget {
                if let ImageSource::Key(key) = key {
                    self.missing.insert(key, held_bytes(&picture));
                }
                continue;
            }
            if let ImageSource::Key(key) = &key {
                self.missing.remove(key);
            }
            self.entries.insert(
                key,
                StoredImage {
                    picture,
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
        let room = (MAX_LIVE_IMAGE_BYTES as usize).saturating_sub(self.live());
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
                .map(|(key, entry)| (key.clone(), entry.picture.clone()))
                .collect(),
        )
    }
}

/// The bytes `picture` takes of a session's live budget. A stored blob is
/// read when it is drawn and takes none.
fn held_bytes(picture: &Picture) -> usize {
    picture.held().map_or(0, |bytes| bytes.len())
}

/// What a session knows of the excerpts its lists and grids show.
#[derive(Debug, Default)]
struct ExcerptState {
    /// The launcher asked for an excerpt and no reply answered it yet: the
    /// session has work even without events.
    asked: bool,
    /// Counts the asks, so a reply clears only the ask its call carried.
    asks: u64,
    /// Each collection the launcher asked an excerpt of, by its key path. The
    /// map is ordered, so the excerpts ride on a call in a stable order.
    excerpts: BTreeMap<String, PathExcerpt>,
}

/// What a session knows of the excerpt of one list or grid.
#[derive(Debug)]
struct PathExcerpt {
    /// The excerpt the launcher shows. It rides on every update, so a call
    /// for a tick or a message keeps the list where the user scrolled it.
    current: CollectionExcerpt,
    /// The start and count of the excerpt the last good reply answered.
    sent: Option<(u32, u32)>,
    /// The start and count of an ask whose tree held fewer items than the
    /// list has there. Asking it again would bring the same tree.
    short: Option<(u32, u32)>,
    /// An excerpt came back empty under the current query and its record
    /// was written.
    cut_logged: bool,
}

impl ExcerptState {
    /// A new query starts every list at the top: what was asked and learnt
    /// under the old one no longer holds.
    fn reset(&mut self) {
        *self = Self {
            asks: self.asks,
            ..Self::default()
        };
    }
}

impl SessionSlot {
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
    pub(super) work: RecurringWork,
    pub(super) fire: SessionFire,
}

/// Queues a `tick` of a key for a session.
pub(super) type SessionFire = Arc<dyn Fn(SessionId, &str) -> bool + Send + Sync>;

/// Timers that never fire, for the unit tests of this module.
#[cfg(test)]
impl Default for SessionTimers {
    fn default() -> Self {
        struct NoTimers;
        impl super::Timers for NoTimers {
            fn after(
                &self,
                _delay: std::time::Duration,
                _job: Box<dyn FnOnce() + Send>,
            ) -> super::TimerCancel {
                super::TimerCancel::none()
            }
        }
        Self {
            work: RecurringWork::new(Arc::new(NoTimers)),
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
        /// The excerpt ask this call answers, by its count.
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
    slots: BTreeMap<SessionId, SessionSlot>,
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
            return Err(OpenRefused::TooMany {
                limit: MAX_SESSIONS,
            });
        }
        // The launcher shows one view at a time and closes the one it
        // showed first, so a second live launcher session of the gadget is
        // a bug. A settings page shows each of its view items beside it.
        let surface = request.surface;
        let live_launcher = self.slots.values().any(|slot| {
            slot.surface == Surface::Launcher
                && matches!(
                    slot.phase,
                    Phase::Opening(_) | Phase::Running { .. } | Phase::Open
                )
        });
        if surface == Surface::Launcher && live_launcher {
            return Err(OpenRefused::AlreadyOpen);
        }
        self.slots.insert(
            id,
            SessionSlot {
                view: request.view.clone(),
                surface,
                tables: ActionTables::default(),
                subscribed: Subscribed::default(),
                held: Vec::new(),
                phase: Phase::Opening(request),
                pending: Vec::new(),
                sink,
                next_seq: 0,
                version: 0,
                resend: false,
                excerpt: ExcerptState::default(),
                images: ImageStore::default(),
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
            slot.excerpt.reset();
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

    /// Queue the action in `slot` of the actionable at `path` of tree
    /// `version` of session `id` as a stamped `action` event.
    pub(super) fn activate(
        &mut self,
        id: SessionId,
        version: u64,
        path: &str,
        slot: Slot,
        stamp: UserStamp,
    ) -> Option<Activated> {
        let session = self.slots.get(&id)?;
        if !matches!(session.phase, Phase::Open) {
            return None;
        }
        let (action, actionable) = session.tables.of(version)?.action(path, slot)?;
        let command = action.command.clone();
        // The key of an actionable in a row or cell names an item for
        // frecency; any other actionable names none.
        let item_key = actionable.item.then(|| actionable.key.clone());
        let view = session.view.clone();
        let seq = self.send(id, UiEvent::Action(command), Some(stamp))?;
        Some(Activated {
            view,
            item_key,
            seq,
        })
    }

    /// Queue the dismiss command of the overlay at `path` of tree `version`
    /// of session `id` as a stamped `action` event, and return its `seq`.
    pub(super) fn dismiss(
        &mut self,
        id: SessionId,
        version: u64,
        path: &str,
        stamp: UserStamp,
    ) -> Option<u64> {
        let session = self.slots.get(&id)?;
        if !matches!(session.phase, Phase::Open) {
            return None;
        }
        let command = session.tables.of(version)?.dismiss(path)?.to_owned();
        self.send(id, UiEvent::Action(command), Some(stamp))
    }

    /// The launcher shows `excerpt` of one list or grid of session `id`.
    /// `true` when that makes work: an ask for the excerpt the last reply
    /// answered, or for one that came back short, only updates what later
    /// calls carry.
    pub(super) fn want_excerpt(&mut self, id: SessionId, excerpt: CollectionExcerpt) -> bool {
        let Some(slot) = self.slots.get_mut(&id) else {
            return false;
        };
        if !matches!(slot.phase, Phase::Open) {
            return false;
        }
        let range = Some((excerpt.start, excerpt.count));
        let resend = slot.resend;
        let known = match slot.excerpt.excerpts.get_mut(&excerpt.key_path) {
            Some(state) => {
                let known = state.short == range || (!resend && state.sent == range);
                state.current = excerpt;
                known
            }
            None => {
                slot.excerpt.excerpts.insert(
                    excerpt.key_path.clone(),
                    PathExcerpt {
                        current: excerpt,
                        sent: None,
                        short: None,
                        cut_logged: false,
                    },
                );
                false
            }
        };
        if known {
            return false;
        }
        slot.excerpt.asks += 1;
        slot.excerpt.asked = true;
        true
    }

    /// Link `index`, in reading order, of the markdown at `path` of tree
    /// `version` of session `id`.
    pub(super) fn link(
        &self,
        id: SessionId,
        version: u64,
        path: &str,
        index: usize,
    ) -> Result<ValidLink, LinkRefused> {
        let slot = self.slots.get(&id).ok_or(LinkRefused::NotOpen)?;
        if !matches!(slot.phase, Phase::Open) {
            return Err(LinkRefused::NotOpen);
        }
        slot.tables
            .of(version)
            .and_then(|table| table.link(path, index))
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

    fn has_work(slot: &SessionSlot) -> bool {
        match slot.phase {
            Phase::Opening(_) | Phase::Closing => true,
            Phase::Open => {
                !slot.pending.is_empty()
                    || slot.woken
                    || slot.excerpt.asked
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
                    slot.excerpt.reset();
                }
                let woke = std::mem::take(&mut slot.woken);
                Some(SessionWork::Update {
                    events,
                    woke,
                    host: HostView {
                        resend: slot.resend,
                        excerpts: slot
                            .excerpt
                            .excerpts
                            .values()
                            .map(|state| state.current.clone())
                            .collect(),
                        images_missing: slot.images.ready(slot.version),
                    },
                    ask: slot.excerpt.asked.then_some(slot.excerpt.asks),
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
            Ok(reply) => reply.wake.iter().copied().take(MAX_WOKEN).collect(),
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
                if *ask == Some(slot.excerpt.asks) {
                    slot.excerpt.asked = false;
                }
                // The view heard which keys to send again; it answers in
                // this call or later, so the list goes either way.
                for key in &host.images_missing {
                    slot.images.missing.remove(key);
                }
                let (message, judged) = match outcome.reply {
                    Ok(reply) => {
                        warnings = subscribe(&self.timers, id, slot, &reply);
                        for asked in &host.excerpts {
                            if let Some(state) = slot.excerpt.excerpts.get_mut(&asked.key_path) {
                                state.sent = Some((asked.start, asked.count));
                                warnings.extend(judge_excerpt(state, asked, &reply.tree));
                            }
                        }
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
            torchsnap_base::best_effort::discard(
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
            SessionSlot {
                phase: Phase::Open,
                view: "forced".into(),
                surface: Surface::Launcher,
                tables: ActionTables::default(),
                subscribed: Subscribed::default(),
                held: Vec::new(),
                pending: Vec::new(),
                sink,
                next_seq: 0,
                version: 0,
                resend: false,
                excerpt: ExcerptState::default(),
                images: ImageStore::default(),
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
fn note_own_wake(slot: &mut SessionSlot, named_itself: bool) -> Option<String> {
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
fn mark_closed(marks: &mut Vec<Mark>, id: SessionId, slot: &mut SessionSlot) {
    if !std::mem::replace(&mut slot.marked_closed, true) {
        marks.push(Mark::Closed(id));
    }
}

/// `slot` leaves the table after the last call of its session returned.
fn forget(marks: &mut Vec<Mark>, id: SessionId, slot: SessionSlot) {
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
    slot: &mut SessionSlot,
    reply: &torchsnap_gadget_services::host_api::views::SessionReply,
) -> Vec<String> {
    let set = slot
        .subscribed
        .timers
        .get_or_insert_with(|| SubscriptionSet::new(timers.work.clone()));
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

    /// Every session ended, as the gadget was turned off. Each line comes
    /// with the session it is about.
    pub(super) fn end_all(&mut self) -> Vec<(SessionId, String)> {
        let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
        sessions
            .into_iter()
            .filter_map(|session| Some((session, self.end(session)?)))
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

/// Whether the tree answered the excerpt `asked` of one list or grid with
/// every item the collection has there. A short excerpt is remembered, so
/// the same ask does not run again; one that came back empty writes a
/// record once per query, since the view's items then take more nodes than
/// a tree holds. A tree without that collection, or with it at another
/// offset, answered something else and is not judged.
fn judge_excerpt(
    state: &mut PathExcerpt,
    asked: &CollectionExcerpt,
    tree: &TreeReply,
) -> Option<String> {
    let TreeReply::Valid(view) = tree else {
        return None;
    };
    let collection = view.collection(&asked.key_path)?;
    if collection.offset != asked.start {
        return None;
    }
    let expected = asked
        .count
        .min(collection.total.saturating_sub(asked.start));
    let delivered = collection.sent;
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
        "An excerpt of {} items from item {} came back empty: one item takes more nodes than a tree holds",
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
    slot: &mut SessionSlot,
    reply: torchsnap_gadget_services::host_api::views::SessionReply,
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
        surface: slot.surface,
        entry,
        stamped: stamp.is_some(),
        answers_input,
        refused: refused_tree,
    };
    let judged = judge_view_effects(kind, reply.effects);
    let images = reply.images;
    let (tree, refused) = match reply.tree {
        TreeReply::Same => {
            slot.resend = false;
            (None, None)
        }
        TreeReply::Valid(tree) => {
            slot.version += 1;
            slot.resend = false;
            slot.tables.push(slot.version, Arc::clone(&tree.actions));
            // A valid tree decides which bytes the session keeps.
            slot.images.name(tree.images.clone(), slot.version);
            keep_excerpts_of(&mut slot.excerpt, &tree);
            (Some(tree), None)
        }
        TreeReply::Refused(reason) => {
            slot.resend = true;
            (None, Some(reason))
        }
    };
    // The bytes of the call are taken against the newest valid tree, also
    // when the call sent no tree.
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

/// Forget the excerpt of a list or grid the newest tree no longer holds, so
/// a later collection under the same key path starts afresh.
fn keep_excerpts_of(state: &mut ExcerptState, tree: &ViewTree) {
    state
        .excerpts
        .retain(|key_path, _| tree.collection(key_path).is_some());
}

/// What a published call leaves for the target beside its message.
pub(super) struct Judged {
    gadget: Vec<torchsnap_gadget_ui::Effect>,
    dropped: Vec<String>,
}

#[cfg(test)]
#[path = "lane_sessions_tests.rs"]
mod tests;
