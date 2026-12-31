// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// View sessions
//
// A view the launcher shows is a session of its gadget: the host mints
// an id, the gadget's lane opens the view, feeds it what the user does
// and closes it again. These are the types the launcher and the lane
// speak across that boundary. Every call the launcher makes is in
// memory and returns at once; the guest calls run on the lane, which
// reports each finished one as a `ViewMessage` through the session's
// sink.
// =========================================================

use std::sync::Arc;

use torchsnap_base::blob::Blob;
use torchsnap_gadget_ui::{Effect, Selection, Standing, TimerPlacement};

use torchsnap_ui_kit::Slot;

use crate::host_api::user_stamp::UserStamp;

pub mod native;
pub mod tree;

pub use tree::{
    ActionableEntry, CollectionEntry, OverlayEntry, ParsedMarkdown, ViewActions, ViewTree,
};

pub use native::{ErasedUi, NativeEvent, NativeReply, TaskSignal, TaskSink, ViewHost};

/// Queues a gadget's `notify` for one of its sessions, or for all of them
/// with `None`.
pub type Notify = Arc<dyn Fn(Option<SessionId>, &str) + Send + Sync>;

/// The id of one open view, minted per gadget and never reused while the
/// process runs. The host's key of a session is the gadget's id and this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(pub u64);

/// The console thread of a view session: every record about the session is
/// in it, whichever call writes the record, so two sessions of one view are
/// told apart.
pub fn session_thread(id: SessionId) -> torchsnap_base::console::ThreadKey {
    torchsnap_base::console::ThreadKey::new(torchsnap_base::console::ThreadKind::Session, id.0)
}

/// What a view opens with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenView {
    pub view: String,
    /// Where the view is shown. A settings page's view opens beside the
    /// launcher's, and its effects are judged by what a page can do.
    pub surface: torchsnap_gadget_ui::Surface,
    pub argument: Option<String>,
    /// The launcher's text after the prefix.
    pub query: String,
    /// The user's interaction that opened the view; `None` for a rebuild.
    pub stamp: Option<UserStamp>,
    /// The view stack went back to this view, which opens it again.
    pub rebuild: bool,
    /// The item the launcher had selected in a list or grid when the view
    /// stack left this view. That collection's first excerpt is built
    /// around it.
    pub remembered: Option<RememberedItem>,
}

/// An item the launcher remembered for a view: its key in the list or grid
/// whose excerpt goes by `key_path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RememberedItem {
    pub key_path: String,
    pub key: String,
}

/// How many items the first excerpt around a remembered item holds.
pub const REMEMBERED_EXCERPT: u32 = 50;

/// The part of one list or grid of a view the launcher shows and wants,
/// counted in items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionExcerpt {
    /// The collection's key path, the keys of its keyed ancestors and its
    /// own, `/`-joined.
    pub key_path: String,
    /// The first item the launcher wants.
    pub start: u32,
    pub count: u32,
    /// The key the launcher has selected.
    pub selected: Option<String>,
    /// The items on screen; their images go out first.
    pub visible: std::ops::Range<u32>,
}

/// What the host tells a view's update beside its events.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostView {
    /// The host refused the last tree, so the next one goes out even when
    /// it did not change.
    pub resend: bool,
    /// The excerpts the launcher shows, one per list or grid it asked for.
    /// Empty before it asked and after a query change, which starts every
    /// collection at the top.
    pub excerpts: Vec<CollectionExcerpt>,
    /// Image keys whose bytes reached the host and were not kept.
    pub images_missing: Vec<String>,
}

/// What happened in an open view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiEvent {
    /// The launcher's text after the prefix.
    Query(String),
    /// The selection came to rest on an actionable or row of a stop, or on
    /// none.
    Selected(Option<Selection>),
    /// The command of the action the user ran.
    Action(String),
    /// A timer of the session fired.
    Tick(String),
    /// A setting the session listens to changed; `value` is JSON.
    Setting { key: String, value: String },
    /// A `notify` of the gadget.
    Message(String),
}

/// What waits in a session's queue: an event of the launcher, or one the
/// host makes itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueuedEvent {
    Ui(UiEvent),
    /// A request a task of the session started is done.
    Completed(u64),
    /// A task of a native view finished; its output waits in the view's
    /// host, under this id.
    TaskDone(u64),
}

impl QueuedEvent {
    /// The launcher's event, `None` for one of the host's.
    #[cfg(any(test, feature = "test-support"))]
    pub fn into_ui(self) -> Option<UiEvent> {
        match self {
            QueuedEvent::Ui(event) => Some(event),
            QueuedEvent::Completed(_) | QueuedEvent::TaskDone(_) => None,
        }
    }
}

/// The text of an event in the console's `events` field: its kind word and
/// its identifying part, as the view got them. The kinds that a gadget's
/// own lane also knows read the same there. A completion's request is the
/// thread `request:<id>` of the record, not part of the text.
impl std::fmt::Display for QueuedEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QueuedEvent::Ui(UiEvent::Query(text)) => write!(f, "query {text}"),
            QueuedEvent::Ui(UiEvent::Selected(Some(selection))) => {
                write!(f, "selection {}", selection.key)
            }
            QueuedEvent::Ui(UiEvent::Selected(None)) => f.write_str("selection none"),
            QueuedEvent::Ui(UiEvent::Action(command)) => write!(f, "action {command}"),
            QueuedEvent::Ui(UiEvent::Tick(id)) => write!(f, "tick {id}"),
            QueuedEvent::Ui(UiEvent::Setting { key, value }) => {
                write!(f, "setting {key}={value}")
            }
            QueuedEvent::Ui(UiEvent::Message(text)) => write!(f, "message {text}"),
            QueuedEvent::Completed(_) => f.write_str("completed"),
            QueuedEvent::TaskDone(id) => write!(f, "task #{id}"),
        }
    }
}

/// An event waiting for its session's next call. `seq` numbers the
/// launcher's events of the session in the order it sent them; an event of
/// the host has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiQueued {
    pub event: QueuedEvent,
    pub stamp: Option<UserStamp>,
    pub seq: u64,
    /// No user input caused the event, or one it replaced: a timer, a
    /// setting change, a `notify`, the echo of the gadget's `set-query`,
    /// a completion that carries no stamp.
    pub gadget: bool,
}

/// What a view's call answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateEntry {
    /// The open the user asked for.
    OpenUser,
    /// The open of a view the stack went back to.
    Rebuild,
    /// A call with the session's events.
    Update,
}

/// Why a session ended without the launcher closing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// The gadget crashed.
    Crashed,
    /// The gadget was turned off.
    Disabled,
    /// The session's own call failed in a way that leaves nothing to show.
    Failed,
}

/// What the lane reports about a session, one message per finished call.
#[derive(Debug, Clone)]
pub enum ViewMessage {
    /// A call of the session finished. Sent also when the tree did not
    /// change, so the launcher knows the call is over.
    Update {
        session: SessionId,
        /// Grows with every valid tree; the tree's actions are addressed by
        /// it.
        version: u64,
        /// The new tree; `None` when it did not change, was refused or the
        /// call failed.
        tree: Option<Arc<ViewTree>>,
        /// Why the host refused the tree the call sent.
        refused: Option<String>,
        /// The error the view's call returned; the session stays open.
        failed: Option<String>,
        /// The view's subscriptions ask for the launcher's selection, so the
        /// launcher sends `selection-changed`.
        subscribes_selection: bool,
        /// The highest `seq` of the events this call took.
        covered: u64,
        effects: Vec<Effect>,
        /// The newest user stamp among the call's events or the open's.
        stamp: Option<UserStamp>,
        entry: UpdateEntry,
        /// The gadget made this change on its own: the call's batch held an
        /// event no user input caused (a timer, a setting change, a
        /// `notify`, the echo of its own `set-query`), also beside events
        /// of the user's. The launcher holds such a change to the dwell
        /// before its actions run. An open, a rebuild included, never is.
        gadget_initiated: bool,
        /// Every image the session holds now. Bytes can arrive in a call
        /// that sends no tree, so the launcher resolves the images of the
        /// tree it shows on every update.
        images: ViewImages,
    },
    /// The view's open returned an error: nothing opened.
    Failed { session: SessionId, reason: String },
    /// The session is gone.
    Ended {
        session: SessionId,
        reason: EndReason,
    },
}

/// Where a session's messages go: the launcher's end of an unbounded
/// channel. The lane pushes into it while it holds its lock, which keeps an
/// `Update` from following an `Ended`; a push never blocks and runs no code
/// of the receiver, so it cannot call back into the host or panic.
pub type ViewSink = tokio::sync::mpsc::UnboundedSender<ViewMessage>;

/// Why a view did not open.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenRefused {
    #[error("the gadget is not running")]
    Closed,
    #[error("the gadget has no view `{0}`")]
    NoSuchView(String),
    #[error("the gadget has a view open in the launcher already")]
    AlreadyOpen,
    #[error("the gadget has {limit} sessions, the most it may have")]
    TooMany { limit: usize },
}

/// The sessions of one gadget, as the launcher reaches them. Every method
/// works in memory and returns at once, so the launcher calls them on its
/// main thread in the order of the user's input.
pub trait ViewSessions: Send + Sync {
    /// Mint a session and queue its open.
    fn open(&self, request: OpenView, sink: ViewSink) -> Result<SessionId, OpenRefused>;

    /// Queue an event for the session. Returns its `seq`, `None` when the
    /// session is not open.
    fn send(&self, session: SessionId, event: UiEvent, stamp: Option<UserStamp>) -> Option<u64>;

    /// End the session. Its view hears `close` when its open had returned.
    fn close(&self, session: SessionId);

    /// The launcher shows `excerpt` of one list or grid of the session's
    /// tree and wants its items. A view call without events follows, unless
    /// the session holds that excerpt already or it came back short before;
    /// the excerpt rides on every later call until a query change.
    fn want_excerpt(&self, session: SessionId, excerpt: CollectionExcerpt);

    /// Run the action in `slot` of the actionable at `path` of the session's tree
    /// `version`, as the user asked at `stamp`. `None` when the session is
    /// not open, the version is no longer held or the tree has no such
    /// action: the activation is dropped.
    fn activate(
        &self,
        session: SessionId,
        version: u64,
        path: &str,
        slot: Slot,
        stamp: UserStamp,
    ) -> Option<Activated>;

    /// The launcher painted the tree `version`, so older ones cannot be
    /// activated any more.
    fn report_painted(&self, session: SessionId, version: u64);

    /// Open link `index`, in reading order, of the markdown at `path` of the
    /// session's tree `version`, as the user asked at `stamp`. The link
    /// opens off the caller's thread; the result says what it opens or why
    /// it does not.
    fn open_link(
        &self,
        session: SessionId,
        version: u64,
        path: &str,
        index: usize,
        stamp: UserStamp,
    ) -> Result<torchsnap_gadget_ui::link::ValidLink, LinkRefused>;

    /// The user closed the overlay at `path` of the session's tree
    /// `version` without one of its actions, at `stamp`: its dismiss
    /// command is queued. Returns its `seq`, `None` when the session is not
    /// open, the version is no longer held or the overlay has no dismiss
    /// command.
    fn dismiss(
        &self,
        session: SessionId,
        version: u64,
        path: &str,
        stamp: UserStamp,
    ) -> Option<u64>;
}

/// An activation the session took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activated {
    /// The view the session shows.
    pub view: String,
    /// The key of the item whose action ran; `None` for the inline and the
    /// empty state.
    pub item_key: Option<String>,
    /// The `seq` of the queued action.
    pub seq: u64,
}

/// The tree a view call answered with, as the host took it.
#[derive(Debug, Clone, Default)]
pub enum TreeReply {
    /// The view sent no tree: it did not change.
    #[default]
    Same,
    Valid(Arc<ViewTree>),
    /// The host refused the tree for this reason.
    Refused(String),
}

/// One view call's answer, converted and validated by the lane's target.
#[derive(Debug, Clone, Default)]
pub struct SessionReply {
    pub tree: TreeReply,
    pub effects: Vec<Effect>,
    /// The complete list of what the view listens to.
    pub subscriptions: Vec<ViewSubscription>,
    /// The pictures of the call: the bytes it sent and the package files its
    /// tree names, checked and shared by content, and the stored blobs its
    /// tree names. A valid tree names the images the session keeps
    /// (`ViewTree::images`).
    pub images: Vec<(ImageSource, Picture)>,
    /// Other sessions of the gadget, and the session itself, whose tasks
    /// the call woke. At most `MAX_WOKEN` entries are read.
    pub wake: Vec<SessionId>,
}

/// Why a markdown link did not open.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkRefused {
    #[error("the view is not open")]
    NotOpen,
    #[error("the tree holds no such link")]
    NoSuchLink,
    #[error("the gadget may not open links of this scheme")]
    Denied,
}

/// Where an image's picture is kept for a session: bytes a view sent under
/// a key (`Key`), a file of the gadget's package by its path (`Asset`), or
/// a blob of the gadget's database (`Blob`). The three never meet, so a key
/// that spells a path names another picture than the file.
pub use torchsnap_ui_kit::primitives::ImageSource;

/// What the launcher draws a picture of a view from.
#[derive(Clone)]
pub enum Picture {
    /// Bytes the host holds.
    Held(Arc<[u8]>),
    /// A blob of the gadget's database, read when the picture is drawn. Its
    /// bytes take no room in the session.
    Stored(Arc<dyn Blob>),
}

impl Picture {
    /// The bytes, of a picture the host holds.
    pub fn held(&self) -> Option<&Arc<[u8]>> {
        match self {
            Picture::Held(bytes) => Some(bytes),
            Picture::Stored(_) => None,
        }
    }
}

/// Held bytes are equal when their content is; stored blobs only as the same
/// handle, as comparing them would read them.
impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Held(a), Self::Held(b)) => Arc::ptr_eq(a, b) || a == b,
            (Self::Stored(a), Self::Stored(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl Eq for Picture {}

impl std::fmt::Debug for Picture {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Held(bytes) => write!(formatter, "Held({} bytes)", bytes.len()),
            Self::Stored(blob) => write!(formatter, "Stored({} bytes)", blob.size_bytes()),
        }
    }
}

/// The pictures a session holds when an update is published, for the
/// launcher to draw the tree's images from.
pub type ViewImages = Arc<std::collections::HashMap<ImageSource, Picture>>;

/// One entry of a view's subscription list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewSubscription {
    /// A tick under `key` every `milliseconds`, placed on the wall clock as
    /// `placement` says.
    Every {
        key: String,
        milliseconds: u32,
        placement: TimerPlacement,
    },
    /// The launcher's selection, as `selection-changed`.
    Selection,
    /// A setting of the gadget, as `setting-changed` once the gadget scope
    /// took the change.
    Setting(String),
    /// The user's copies, which only the gadget scope hears of.
    Clipboard,
    /// A source of another host version.
    Extension(String),
}

/// What a session call of the lane's target produced.
#[derive(Debug, Clone)]
pub struct SessionOutcome {
    /// `Err` is the text the view's call failed with.
    pub reply: Result<SessionReply, String>,
    /// A gadget-scope task was woken: the lane calls the gadget next.
    pub wake_gadget: bool,
    /// The console operation of the call, so the records the host writes
    /// about its effects join it. `None` while the console is off.
    pub op: Option<torchsnap_base::console::OpId>,
}

/// What the host does with the effects of one view call.
#[derive(Debug, Default, PartialEq)]
pub struct JudgedEffects {
    /// For the launcher, in order.
    pub ui: Vec<Effect>,
    /// Gadget-wide effects a `to_gadget` asked for, which the host carries
    /// out as it does a background call's.
    pub gadget: Vec<Effect>,
    /// The names of the effects dropped, for the gadget's console.
    pub dropped: Vec<&'static str>,
}

/// What a view call was, for the effects it may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallKind {
    /// Where the session of the call is shown.
    pub surface: torchsnap_gadget_ui::Surface,
    pub entry: UpdateEntry,
    /// The call's batch held an event of the user's.
    pub stamped: bool,
    pub answers_input: bool,
    /// The host refused the tree the call sent.
    pub refused: bool,
}

impl CallKind {
    /// How the console names the call.
    pub fn name(self) -> &'static str {
        match (self.entry, self.stamped) {
            (UpdateEntry::OpenUser, true) => "open",
            (UpdateEntry::OpenUser, false) => "open without a user event",
            (UpdateEntry::Rebuild, _) => "rebuild",
            (UpdateEntry::Update, true) => "update with a user event",
            (UpdateEntry::Update, false) => "update without a user event",
        }
    }

    /// The standing the call's effects are judged by.
    fn standing(self) -> Standing {
        // A settings page has no query to answer, no list to select in and
        // no launcher to close or dismiss: what it can show is a message.
        if self.surface == torchsnap_gadget_ui::Surface::Settings {
            return Standing::ViewMessageOnly;
        }
        match (self.entry, self.stamped) {
            (UpdateEntry::OpenUser | UpdateEntry::Update, true) if self.answers_input => {
                Standing::ViewAnswering
            }
            (UpdateEntry::OpenUser | UpdateEntry::Update, true) => Standing::ViewUserEvent,
            (UpdateEntry::Rebuild, _) | (UpdateEntry::OpenUser, false) => Standing::ViewMessageOnly,
            (UpdateEntry::Update, false) => Standing::ViewUnstampedUpdate,
        }
    }
}

/// Judge the effects of a view call by what the call was. The user's open
/// and a call with a user event may ask for every effect of the view's
/// own UI, opening Settings only when the call answers what the user typed
/// or ran. A rebuild and an open without the user's stamp may only show a
/// message, and a call without a user event may only show a message or go
/// back. `rerun-query`, `report-problem` and `clear-problem` pass from
/// every call, as they do at gadget scope. A refused tree's `set-query` and
/// `select` point into a tree the launcher never shows, so they go.
pub fn judge_view_effects(kind: CallKind, effects: Vec<Effect>) -> JudgedEffects {
    let mut judged = JudgedEffects::default();
    for effect in effects {
        if matches!(
            effect,
            Effect::RerunQuery | Effect::ReportProblem(_) | Effect::ClearProblem
        ) {
            judged.gadget.push(effect);
            continue;
        }
        let honoured = match &effect {
            Effect::SetQuery(_) | Effect::Select(_) if kind.refused => false,
            _ => effect.honoured_in(kind.standing()),
        };
        if honoured {
            judged.ui.push(effect);
        } else {
            judged.dropped.push(effect.name());
        }
    }
    judged
}

/// The most sessions one gadget may have, closing ones counted.
pub const MAX_SESSIONS: usize = 8;

/// How many entries of a result's `wake` list the host reads.
pub const MAX_WOKEN: usize = 8;

#[cfg(test)]
mod tests;
