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

use torchsnap_gadget_ui::ui::ValidView;
use torchsnap_gadget_ui::{Effect, Slot};

use crate::commands::types::EntryIcon;
use crate::gadgets::UserStamp;

/// The id of one open view, minted per gadget and never reused while the
/// process runs. The host's key of a session is the gadget's id and this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(pub u64);

/// What a view opens with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenView {
    pub view: String,
    pub argument: Option<String>,
    /// The launcher's text after the prefix.
    pub query: String,
    /// The user's interaction that opened the view; `None` for a rebuild.
    pub stamp: Option<UserStamp>,
    /// The view stack went back to this view, which opens it again.
    pub rebuild: bool,
}

/// What happened in an open view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiEvent {
    /// The launcher's text after the prefix.
    Query(String),
    /// The selection came to rest on a stop, or on none.
    Selected(Option<String>),
    /// The command of the action the user ran.
    Action(String),
    /// A timer of the session fired.
    Tick(String),
    /// A setting the session listens to changed; `value` is JSON.
    Setting { key: String, value: String },
    /// A `notify` of the gadget.
    Message(String),
}

/// An event waiting for its session's next call. `seq` numbers the
/// session's events in the order the launcher sent them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiQueued {
    pub event: UiEvent,
    pub stamp: Option<UserStamp>,
    pub seq: u64,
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
        tree: Option<Arc<ValidView<EntryIcon>>>,
        /// Why the host refused the tree the call sent.
        refused: Option<String>,
        /// The error the view's call returned; the session stays open.
        failed: Option<String>,
        /// The highest `seq` of the events this call took.
        covered: u64,
        effects: Vec<Effect>,
        /// The newest user stamp among the call's events or the open's.
        stamp: Option<UserStamp>,
        entry: UpdateEntry,
        /// The call answered what the user typed or ran: its batch held a
        /// stamped query change or action, or it was the open the user
        /// asked for. A tree that does not answer the user is held to the
        /// dwell before its actions run.
        answers_input: bool,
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
    #[error("the gadget has {0} sessions, the most it may have")]
    TooMany(usize),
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

    /// Run the action in `slot` of the stop at `path` of the session's tree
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
#[derive(Debug, Clone)]
pub(crate) enum TreeReply {
    /// The view sent no tree: it did not change.
    Same,
    Valid(Arc<ValidView<EntryIcon>>),
    /// The host refused the tree for this reason.
    Refused(String),
}

/// One view call's answer, converted and validated by the lane's target.
#[derive(Debug, Clone)]
pub(crate) struct SessionReply {
    pub(crate) tree: TreeReply,
    pub(crate) effects: Vec<Effect>,
}

/// What a session call of the lane's target produced.
#[derive(Debug, Clone)]
pub(crate) struct SessionOutcome {
    /// `Err` is the text the view's call failed with.
    pub(crate) reply: Result<SessionReply, String>,
    /// A gadget-scope task was woken: the lane calls the gadget next.
    pub(crate) wake_gadget: bool,
}

/// The most sessions one gadget may have, closing ones counted.
pub(crate) const MAX_SESSIONS: usize = 8;
