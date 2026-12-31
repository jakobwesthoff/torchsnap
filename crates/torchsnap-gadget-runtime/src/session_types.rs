// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// What the lane queues and reads back
//
// A gadget's lane queues what happens in each of its view
// sessions, calls the gadget with it and reads what the call
// answered. These are the types it does that with. The
// launcher sees none of them; what it speaks with a session
// is in `torchsnap_gadget_services::host_api::views`.
// =========================================================

use std::sync::Arc;

use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::host_api::views::{
    CollectionExcerpt, ImageSource, Picture, SessionId, UiEvent, ViewTree,
};
use torchsnap_gadget_ui::{Effect, TimerPlacement};

/// The console thread of a view session: every record about the session is
/// in it, whichever call writes the record, so two sessions of one view are
/// told apart.
pub(crate) fn session_thread(id: SessionId) -> torchsnap_base::console::ThreadKey {
    torchsnap_base::console::ThreadKey::new(torchsnap_base::console::ThreadKind::Session, id.0)
}

/// What the host tells a view's update beside its events.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct HostView {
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

/// What waits in a session's queue: an event of the launcher, or one the
/// host makes itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum QueuedEvent {
    Ui(UiEvent),
    /// A request a task of the session started is done.
    Completed(u64),
}

impl QueuedEvent {
    /// The launcher's event, `None` for one of the host's.
    #[cfg(test)]
    pub fn into_ui(self) -> Option<UiEvent> {
        match self {
            QueuedEvent::Ui(event) => Some(event),
            QueuedEvent::Completed(_) => None,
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
        }
    }
}

/// An event waiting for its session's next call. `seq` numbers the
/// launcher's events of the session in the order it sent them; an event of
/// the host has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UiQueued {
    pub event: QueuedEvent,
    pub stamp: Option<UserStamp>,
    pub seq: u64,
    /// No user input caused the event, or one it replaced: a timer, a
    /// setting change, a `notify`, the echo of the gadget's `set-query`,
    /// a completion that carries no stamp.
    pub gadget: bool,
}

/// The tree a view call answered with, as the host took it.
#[derive(Debug, Clone, Default)]
pub(crate) enum TreeReply {
    /// The view sent no tree: it did not change.
    #[default]
    Same,
    Valid(Arc<ViewTree>),
    /// The host refused the tree for this reason.
    Refused(String),
}

/// One view call's answer, converted and validated by the lane's target.
#[derive(Debug, Clone, Default)]
pub(crate) struct SessionReply {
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

/// One entry of a view's subscription list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ViewSubscription {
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
pub(crate) struct SessionOutcome {
    /// `Err` is the text the view's call failed with.
    pub reply: Result<SessionReply, String>,
    /// A gadget-scope task was woken: the lane calls the gadget next.
    pub wake_gadget: bool,
    /// The console operation of the call, so the records the host writes
    /// about its effects join it. `None` while the console is off.
    pub op: Option<torchsnap_base::console::OpId>,
}

/// How many entries of a result's `wake` list the host reads.
pub(crate) const MAX_WOKEN: usize = 8;

#[cfg(test)]
#[path = "session_types_tests.rs"]
mod tests;
