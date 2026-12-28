// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The view sessions of the fake ports. A fake that opens views hands out
//! the handles of one [`ViewRecorder`], for the launcher and the settings
//! page alike: it records what the window asked of each session, and the
//! test drives a session through the sink the window gave.

use std::sync::{Arc, Mutex, MutexGuard};

use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Slot;

use crate::ports::launcher::{
    CollectionExcerpt, OpenView, SessionId, ViewHandle, ViewInput, ViewMessage, ViewSink,
};
use crate::views::activation::UserActivation;

/// A view session as a test names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewSession {
    pub gadget: GadgetId,
    pub id: SessionId,
}

/// A view call a window made, in the order it came.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewCall {
    Open(GadgetId, OpenView),
    Send(ViewSession, ViewInput),
    Activate {
        session: ViewSession,
        version: u64,
        path: String,
        slot: Slot,
    },
    Painted(ViewSession, u64),
    /// The window asked for an excerpt of the view's long list or grid.
    Excerpt(ViewSession, CollectionExcerpt),
    /// The window asked the host to open link `index` of the markdown at
    /// `path` of a view.
    OpenLink {
        session: ViewSession,
        version: u64,
        path: String,
        index: usize,
    },
    /// The window asked the host to close the overlay at `path`.
    Dismiss {
        session: ViewSession,
        version: u64,
        path: String,
    },
    /// The window dropped the session's handle.
    Close(ViewSession),
}

/// The record of the view sessions a fake port opened. Clones share it.
#[derive(Clone, Default)]
pub struct ViewRecorder(Arc<Mutex<Recorded>>);

#[derive(Default)]
struct Recorded {
    calls: Vec<ViewCall>,
    /// Every session opened, in order. Its id is its place, counted from 1.
    sessions: Vec<Opened>,
    /// The stamp of each `send`, in order: its value, or `None`.
    send_stamps: Vec<Option<u64>>,
    /// The stamp of each `activate` that was taken, in order.
    activation_stamps: Vec<u64>,
    drop_activations: bool,
    refuse_links: bool,
    next_seq: u64,
}

struct Opened {
    session: ViewSession,
    view: String,
    /// Kept after the handle is dropped, so a test can send a window the
    /// late message of a session it closed.
    sink: Arc<ViewSink>,
    open: bool,
    /// The version the window reported painted last. As the host does, the
    /// handle drops an activation of an older one.
    painted: Option<u64>,
}

impl ViewRecorder {
    fn lock(&self) -> MutexGuard<'_, Recorded> {
        self.0
            .lock()
            .expect("no test thread panics while holding the lock")
    }

    /// Opens a session of `gadget`, as a port's open does.
    pub fn open(
        &self,
        gadget: &GadgetId,
        request: OpenView,
        sink: ViewSink,
    ) -> Box<dyn ViewHandle> {
        let mut recorded = self.lock();
        let session = ViewSession {
            gadget: gadget.clone(),
            id: SessionId(recorded.sessions.len() as u64 + 1),
        };
        recorded.sessions.push(Opened {
            session: session.clone(),
            view: request.view.clone(),
            sink: Arc::new(sink),
            open: true,
            painted: None,
        });
        recorded.calls.push(ViewCall::Open(gadget.clone(), request));
        Box::new(RecordingView {
            session,
            recorder: self.clone(),
        })
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<ViewCall> {
        self.lock().calls.clone()
    }

    /// The calls since the last take.
    pub fn take_calls(&self) -> Vec<ViewCall> {
        std::mem::take(&mut self.lock().calls)
    }

    /// The stamp of each `send` since the last take, in order.
    pub fn take_send_stamps(&self) -> Vec<Option<u64>> {
        std::mem::take(&mut self.lock().send_stamps)
    }

    /// The stamp of each `activate` taken since the last take, in order.
    pub fn take_activation_stamps(&self) -> Vec<u64> {
        std::mem::take(&mut self.lock().activation_stamps)
    }

    /// The number the latest `send` got, 0 before the first.
    pub fn last_seq(&self) -> u64 {
        self.lock().next_seq
    }

    /// Makes every `open_link` answer `false`, as the host does for a
    /// link the gadget may not open.
    pub fn refuse_links(&self) {
        self.lock().refuse_links = true;
    }

    /// Makes every `activate` answer `false`, as the host does for a
    /// version it no longer holds.
    pub fn drop_activations(&self) {
        self.lock().drop_activations = true;
    }

    /// The sessions whose handle a window still holds, with their view
    /// names, in the order they opened.
    pub fn open_sessions(&self) -> Vec<(ViewSession, String)> {
        self.lock()
            .sessions
            .iter()
            .filter(|opened| opened.open)
            .map(|opened| (opened.session.clone(), opened.view.clone()))
            .collect()
    }

    /// Hands `message` to the sink of session `id`, open or closed, as the
    /// host's queued messages arrive. `false` when no session of that id
    /// was opened.
    pub fn deliver(&self, id: SessionId, message: ViewMessage) -> bool {
        let sink = self
            .lock()
            .sessions
            .iter()
            .find(|opened| opened.session.id == id)
            .map(|opened| Arc::clone(&opened.sink));
        // Called with the lock let go: a sink may run code that drops a
        // handle.
        sink.map(|sink| sink(message)).is_some()
    }
}

/// The handle of one recorded session.
struct RecordingView {
    session: ViewSession,
    recorder: ViewRecorder,
}

impl RecordingView {
    fn record(&self, call: ViewCall) {
        self.recorder.lock().calls.push(call);
    }
}

impl ViewHandle for RecordingView {
    fn gadget(&self) -> &GadgetId {
        &self.session.gadget
    }

    fn id(&self) -> SessionId {
        self.session.id
    }

    fn send(&self, input: ViewInput, stamp: Option<UserStamp>) -> Option<u64> {
        let mut recorded = self.recorder.lock();
        recorded
            .calls
            .push(ViewCall::Send(self.session.clone(), input));
        recorded.send_stamps.push(stamp.map(|stamp| stamp.value));
        recorded.next_seq += 1;
        Some(recorded.next_seq)
    }

    fn activate(&self, version: u64, path: &str, slot: Slot, activation: UserActivation) -> bool {
        let mut recorded = self.recorder.lock();
        let stale = recorded.sessions.iter().any(|opened| {
            opened.session.id == self.session.id
                && opened.painted.is_some_and(|painted| version < painted)
        });
        if stale {
            return false;
        }
        recorded.activation_stamps.push(activation.stamp().value);
        recorded.calls.push(ViewCall::Activate {
            session: self.session.clone(),
            version,
            path: path.to_owned(),
            slot,
        });
        !recorded.drop_activations
    }

    fn report_painted(&self, version: u64) {
        let mut recorded = self.recorder.lock();
        if let Some(opened) = recorded
            .sessions
            .iter_mut()
            .find(|opened| opened.session.id == self.session.id)
        {
            opened.painted = Some(version);
        }
        recorded
            .calls
            .push(ViewCall::Painted(self.session.clone(), version));
    }

    fn want_excerpt(&self, excerpt: CollectionExcerpt) {
        self.record(ViewCall::Excerpt(self.session.clone(), excerpt));
    }

    fn open_link(
        &self,
        version: u64,
        path: &str,
        index: usize,
        _activation: UserActivation,
    ) -> bool {
        if self.recorder.lock().refuse_links {
            return false;
        }
        self.record(ViewCall::OpenLink {
            session: self.session.clone(),
            version,
            path: path.to_owned(),
            index,
        });
        true
    }

    fn dismiss(&self, version: u64, path: &str, _activation: UserActivation) -> bool {
        self.record(ViewCall::Dismiss {
            session: self.session.clone(),
            version,
            path: path.to_owned(),
        });
        true
    }
}

impl Drop for RecordingView {
    fn drop(&mut self) {
        let mut recorded = self.recorder.lock();
        if let Some(opened) = recorded
            .sessions
            .iter_mut()
            .find(|opened| opened.session.id == self.session.id)
        {
            opened.open = false;
        }
        recorded.calls.push(ViewCall::Close(self.session.clone()));
    }
}
