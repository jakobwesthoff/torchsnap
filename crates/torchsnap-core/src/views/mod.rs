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

use torchsnap_gadget_ui::model::ValidView;
use torchsnap_gadget_ui::{Effect, Slot};

use crate::commands::types::EntryIcon;
use crate::gadgets::UserStamp;

pub(crate) mod native;

pub use native::{ErasedUi, NativeEvent, NativeReply, TaskSignal, TaskSink, ViewHost};

/// Queues a gadget's `notify` for one of its sessions, or for all of them
/// with `None`.
pub type Notify = Arc<dyn Fn(Option<SessionId>, &str) + Send + Sync>;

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
    /// The key the launcher had selected when the view stack left this
    /// view. The first window is built around it.
    pub remembered: Option<String>,
}

/// The part of a view's collection the launcher shows and wants, counted
/// in items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionWindow {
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
    /// The window the launcher shows. `None` before it asked for one and
    /// after a query change, which starts at the top.
    pub window: Option<CollectionWindow>,
    /// Image keys whose bytes reached the host and were not kept.
    pub images_missing: Vec<String>,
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

/// What waits in a session's queue: an event of the launcher, or one the
/// host makes itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum QueuedEvent {
    Ui(UiEvent),
    /// A request a task of the session started is done.
    Completed(u64),
    /// A task of a native view finished; its output waits in the view's
    /// host, under this id.
    TaskDone(u64),
}

impl QueuedEvent {
    /// The launcher's event, `None` for one of the host's.
    #[cfg(test)]
    pub(crate) fn into_ui(self) -> Option<UiEvent> {
        match self {
            QueuedEvent::Ui(event) => Some(event),
            QueuedEvent::Completed(_) | QueuedEvent::TaskDone(_) => None,
        }
    }
}

/// An event waiting for its session's next call. `seq` numbers the
/// launcher's events of the session in the order it sent them; an event of
/// the host has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UiQueued {
    pub(crate) event: QueuedEvent,
    pub(crate) stamp: Option<UserStamp>,
    pub(crate) seq: u64,
    /// No user input caused the event, or one it replaced: a timer, a
    /// setting change, a `notify`, the echo of the gadget's `set-query`,
    /// a completion that carries no stamp.
    pub(crate) gadget: bool,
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
        /// The parsed markdown of the newest tree. The `n`th link of a
        /// document, counting the inlines that keep a target, opens by
        /// [`ViewSessions::open_link`] at `<node path>#link<n>`.
        markdown: ViewMarkdown,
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

    /// The launcher shows `window` of the session's collection and wants
    /// its items. A view call without events follows, unless the session
    /// holds that window already or it came back short before; the window
    /// rides on every later call until a query change.
    fn want_window(&self, session: SessionId, window: CollectionWindow);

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

    /// Open the markdown link at `path` (`<node path>#link<n>`) of the
    /// session's tree `version`, as the user asked at `stamp`. The link
    /// opens off the caller's thread; the result says what it opens or why
    /// it does not.
    fn open_link(
        &self,
        session: SessionId,
        version: u64,
        path: &str,
        stamp: UserStamp,
    ) -> Result<torchsnap_gadget_ui::link::ValidLink, LinkRefused>;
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
pub(crate) enum TreeReply {
    /// The view sent no tree: it did not change.
    #[default]
    Same,
    Valid(Arc<ValidView<EntryIcon>>),
    /// The host refused the tree for this reason.
    Refused(String),
}

/// One view call's answer, converted and validated by the lane's target.
#[derive(Debug, Clone, Default)]
pub(crate) struct SessionReply {
    pub(crate) tree: TreeReply,
    pub(crate) effects: Vec<Effect>,
    /// The complete list of what the view listens to.
    pub(crate) subscriptions: Vec<ViewSubscription>,
    /// Image bytes the call brought, checked and shared by content: the
    /// bytes it sent and the package files its tree names.
    pub(crate) images: Vec<(StoreKey, Arc<[u8]>)>,
    /// What a valid tree names, so the session keeps only those bytes.
    /// `None` when the call sent no valid tree.
    pub(crate) named_images: Option<std::collections::HashSet<StoreKey>>,
    /// Other sessions of the gadget, and the session itself, whose tasks
    /// the call woke. At most `MOST_WOKEN` entries are read.
    pub(crate) wake: Vec<SessionId>,
    /// The parsed markdown nodes of a valid tree, by node path.
    pub(crate) markdown: std::collections::HashMap<String, Arc<torchsnap_markdown::Document>>,
    /// The links of a valid tree's markdown by `<node path>#link<n>`.
    pub(crate) links: Vec<(String, torchsnap_gadget_ui::link::ValidLink)>,
}

/// The parsed markdown of the tree an update carries, by node path.
pub type ViewMarkdown = Arc<std::collections::HashMap<String, Arc<torchsnap_markdown::Document>>>;

/// Why a markdown link did not open.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkRefused {
    #[error("the view is not open")]
    NotOpen,
    #[error("the tree holds no such link")]
    NoSuchLink,
    #[error("the gadget may not open links of this scheme")]
    NotPermitted,
}

/// Where an image's bytes are kept for a session: bytes a view sent under
/// a key, or a file of the gadget's package by its path. The two never
/// meet, so a key that spells a path names other bytes than the file.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StoreKey {
    Bytes(String),
    Asset(String),
}

/// The image bytes a session holds when an update is published, for the
/// launcher to draw the tree's images from.
pub type ViewImages = Arc<std::collections::HashMap<StoreKey, Arc<[u8]>>>;

/// One entry of a view's subscription list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewSubscription {
    /// A tick under `key` every `milliseconds`.
    Every { key: String, milliseconds: u32 },
    /// The launcher's selection, as `selection-changed`.
    Selection,
    /// A setting of the gadget, as `setting-changed` once the gadget scope
    /// took the change.
    Setting(String),
    /// A source of another host version.
    Extension(String),
}

/// What a session call of the lane's target produced.
#[derive(Debug, Clone)]
pub(crate) struct SessionOutcome {
    /// `Err` is the text the view's call failed with.
    pub(crate) reply: Result<SessionReply, String>,
    /// A gadget-scope task was woken: the lane calls the gadget next.
    pub(crate) wake_gadget: bool,
}

/// What the host does with the effects of one view call.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct JudgedEffects {
    /// For the launcher, in order.
    pub(crate) ui: Vec<Effect>,
    /// Gadget-wide effects a `to_gadget` asked for, which the host carries
    /// out as it does a background call's.
    pub(crate) gadget: Vec<Effect>,
    /// The names of the effects dropped, for the gadget's console.
    pub(crate) dropped: Vec<&'static str>,
}

/// What a view call was, for the effects it may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CallKind {
    pub(crate) entry: UpdateEntry,
    /// The call's batch held an event of the user's.
    pub(crate) stamped: bool,
    pub(crate) answers_input: bool,
    /// The host refused the tree the call sent.
    pub(crate) refused: bool,
}

impl CallKind {
    /// How the console names the call.
    pub(crate) fn name(self) -> &'static str {
        match (self.entry, self.stamped) {
            (UpdateEntry::OpenUser, true) => "open",
            (UpdateEntry::OpenUser, false) => "open without a user event",
            (UpdateEntry::Rebuild, _) => "rebuild",
            (UpdateEntry::Update, true) => "update with a user event",
            (UpdateEntry::Update, false) => "update without a user event",
        }
    }
}

/// Judge the effects of a view call by what the call was. The user's open
/// and a call with a user event may ask for every effect of the view's
/// own UI, opening Settings only when the call answers what the user typed
/// or ran. A rebuild and an open without the user's stamp may only show a
/// message, and a call without a user
/// event may only show a message or go back. `rerun-query`,
/// `report-problem` and `clear-problem`, which a view asks for through
/// `to_gadget`, pass from every call, as they do at gadget scope. A refused
/// tree's `set-query` and `select` point into a tree the launcher never
/// shows, so they go.
pub(crate) fn judge_view_effects(kind: CallKind, effects: Vec<Effect>) -> JudgedEffects {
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
            Effect::Extension { .. } => false,
            Effect::ShowMessage(_) => true,
            _ => match (kind.entry, kind.stamped) {
                (UpdateEntry::OpenUser, true) | (UpdateEntry::Update, true) => {
                    !matches!(effect, Effect::OpenSettings) || kind.answers_input
                }
                (UpdateEntry::Rebuild, _) | (UpdateEntry::OpenUser, false) => false,
                (UpdateEntry::Update, false) => matches!(effect, Effect::CloseView),
            },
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
pub(crate) const MAX_SESSIONS: usize = 8;

/// How many entries of a result's `wake` list the host reads.
pub(crate) const MOST_WOKEN: usize = 8;

#[cfg(test)]
mod tests {
    use super::*;
    use torchsnap_gadget_ui::ViewRequest;

    fn kind(entry: UpdateEntry, stamped: bool, answers_input: bool) -> CallKind {
        CallKind {
            entry,
            stamped,
            answers_input,
            refused: false,
        }
    }

    /// Every effect a view can return, one of each.
    fn every_effect() -> Vec<Effect> {
        vec![
            Effect::Dismiss,
            Effect::CloseView,
            Effect::OpenView(ViewRequest::named("entry")),
            Effect::OpenSettings,
            Effect::ShowMessage("m".into()),
            Effect::SetQuery("q".into()),
            Effect::Select("k".into()),
            Effect::RerunQuery,
            Effect::ReportProblem("p".into()),
            Effect::ClearProblem,
        ]
    }

    fn names(effects: &[Effect]) -> Vec<&'static str> {
        effects.iter().map(Effect::name).collect()
    }

    #[test]
    fn each_call_kind_honours_its_row_of_the_effects_matrix() {
        let ui = |kind: CallKind| names(&judge_view_effects(kind, every_effect()).ui);
        let all_ui = [
            "dismiss",
            "close-view",
            "open-view",
            "open-settings",
            "show-message",
            "set-query",
            "select",
        ];
        assert_eq!(ui(kind(UpdateEntry::OpenUser, true, true)), all_ui);
        assert_eq!(
            ui(kind(UpdateEntry::OpenUser, false, false)),
            ["show-message"],
            "an open without the user's stamp is held to a rebuild's row"
        );
        assert_eq!(
            ui(kind(UpdateEntry::Rebuild, false, false)),
            ["show-message"]
        );
        assert_eq!(ui(kind(UpdateEntry::Update, true, true)), all_ui);
        assert_eq!(
            ui(kind(UpdateEntry::Update, true, false)),
            [
                "dismiss",
                "close-view",
                "open-view",
                "show-message",
                "set-query",
                "select"
            ],
            "open-settings needs an answer to what the user typed or ran"
        );
        assert_eq!(
            ui(kind(UpdateEntry::Update, false, false)),
            ["close-view", "show-message"]
        );
    }

    #[test]
    fn gadget_wide_effects_pass_from_every_call() {
        for entry in [
            UpdateEntry::OpenUser,
            UpdateEntry::Rebuild,
            UpdateEntry::Update,
        ] {
            for stamped in [false, true] {
                let judged = judge_view_effects(kind(entry, stamped, false), every_effect());
                assert_eq!(
                    names(&judged.gadget),
                    ["rerun-query", "report-problem", "clear-problem"],
                    "{entry:?} {stamped}"
                );
            }
        }
    }

    #[test]
    fn what_a_call_may_not_ask_for_is_dropped_by_name() {
        let judged = judge_view_effects(kind(UpdateEntry::Rebuild, false, false), every_effect());
        assert_eq!(
            judged.dropped,
            [
                "dismiss",
                "close-view",
                "open-view",
                "open-settings",
                "set-query",
                "select"
            ]
        );
    }

    #[test]
    fn select_and_set_query_of_a_refused_tree_are_dropped() {
        let refused = CallKind {
            refused: true,
            ..kind(UpdateEntry::Update, true, true)
        };
        let judged = judge_view_effects(refused, every_effect());
        assert!(!names(&judged.ui).contains(&"select"));
        assert!(!names(&judged.ui).contains(&"set-query"));
        assert!(names(&judged.ui).contains(&"dismiss"));
    }

    #[test]
    fn an_extension_effect_is_dropped() {
        let judged = judge_view_effects(
            kind(UpdateEntry::OpenUser, true, true),
            vec![Effect::Extension {
                kind: "later".into(),
                args: Vec::new(),
            }],
        );
        assert!(judged.ui.is_empty());
        assert_eq!(judged.dropped, ["extension"]);
    }

    #[test]
    fn a_call_kind_names_itself_for_the_console() {
        assert_eq!(kind(UpdateEntry::OpenUser, true, true).name(), "open");
        assert_eq!(
            kind(UpdateEntry::OpenUser, false, false).name(),
            "open without a user event"
        );
        assert_eq!(kind(UpdateEntry::Rebuild, false, false).name(), "rebuild");
        assert_eq!(
            kind(UpdateEntry::Update, true, false).name(),
            "update with a user event"
        );
        assert_eq!(
            kind(UpdateEntry::Update, false, false).name(),
            "update without a user event"
        );
    }
}
