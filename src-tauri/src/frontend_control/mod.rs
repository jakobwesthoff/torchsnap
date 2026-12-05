// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Control API — the launcher webview's side
//
// The control server (`control`) drives the launcher through the
// `ControlHost` trait. In the Tauri app the launcher is a webview, and
// this module is the host implementation: it reaches the frontend
// with a `Channel<ControlCommand>` rather than global events (typed,
// targeted at the launcher webview, and failing once that webview is
// gone), and it does the window work on the main thread.
// =========================================================

pub mod host;
pub mod snapshot;

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;

use serde::Serialize;
use tauri::ipc::Channel;

use crate::control::handler::ControlError;

use snapshot::PendingSnapshot;

// =========================================================
// ControlCommand — typed messages pushed to the frontend
// =========================================================

/// Messages sent from the control server to the frontend
/// through a Tauri `Channel`. The frontend's `useControlChannel`
/// hook dispatches these to the appropriate state setters.
#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ControlCommand {
    /// Reset the launcher UI state (query, selection, gadget view).
    Dismiss,
    /// Set the search input text.
    SetQuery { text: String },
    /// Answer with `control_report_snapshot` and this `request_id`.
    ReportSnapshot { request_id: u64 },
}

// =========================================================
// ControlChannelState — shared channel to the frontend
// =========================================================

/// Holds the Tauri channel to the frontend, set by the
/// `control_subscribe` command. Handlers push `ControlCommand`
/// messages through this channel.
///
/// A send through a webview channel is a `webview.eval`, which fails
/// only when the webview is gone; the channel is then forgotten until
/// a new page subscribes. While a page reloads and before the new one
/// subscribes, a send succeeds and the command is lost.
///
/// `pending` holds the requests waiting for the frontend's answer
/// (`snapshot.rs`), each with the id of the channel it went out on.
/// Lock order: `pending` is locked alone or while `channel` is held,
/// never the other way round, and no lock is held while sending.
pub struct ControlChannelState {
    channel: Mutex<Option<Channel<ControlCommand>>>,
    pending: Mutex<HashMap<u64, PendingSnapshot>>,
    next_request_id: AtomicU64,
}

impl ControlChannelState {
    pub fn new() -> Self {
        Self {
            channel: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            next_request_id: AtomicU64::new(1),
        }
    }

    /// Store a new channel from a `control_subscribe` invocation.
    ///
    /// The page behind the old channel is gone, so requests sent on it
    /// will not be answered: dropping their senders wakes their waiters
    /// at once. The swap and this cleanup happen under one `channel`
    /// lock, so a request took either the old channel before it (and is
    /// dropped here) or the new one after it (and is kept).
    pub fn set(&self, channel: Channel<ControlCommand>) {
        let mut stored = self.channel.lock().expect("channel lock not poisoned");
        let new_id = channel.id();
        *stored = Some(channel);
        self.pending
            .lock()
            .expect("pending lock not poisoned")
            .retain(|_, pending| pending.channel_id == new_id);
    }

    /// Whether a frontend has subscribed and its webview was not found
    /// gone by a send since. A page that is reloading still counts.
    pub fn is_subscribed(&self) -> bool {
        self.channel
            .lock()
            .expect("channel lock not poisoned")
            .is_some()
    }

    /// Hand a command to the frontend's webview.
    ///
    /// `Channel::send` runs the channel's callback on this thread, so
    /// the lock is not held while sending: a callback may call back into
    /// this state.
    fn send(&self, command: ControlCommand) -> Result<(), NotConnected> {
        let channel = self
            .channel
            .lock()
            .expect("channel lock not poisoned")
            .clone()
            .ok_or(NotConnected)?;
        self.send_on(&channel, command)
    }

    /// Send on a channel taken out of the state earlier, forgetting it
    /// when its webview is gone.
    fn send_on(
        &self,
        channel: &Channel<ControlCommand>,
        command: ControlCommand,
    ) -> Result<(), NotConnected> {
        if channel.send(command).is_ok() {
            return Ok(());
        }
        // The webview is gone. A page that subscribed in the meantime
        // keeps its channel.
        let mut stored = self.channel.lock().expect("channel lock not poisoned");
        if stored.as_ref().is_some_and(|c| c.id() == channel.id()) {
            *stored = None;
        }
        Err(NotConnected)
    }

    /// Hand a command to the frontend, as a control method's answer:
    /// `InvalidState` when no frontend could take it.
    pub fn deliver(&self, command: ControlCommand) -> Result<(), ControlError> {
        self.send(command)
            .map_err(|NotConnected| ControlError::InvalidState {
                message: NOT_CONNECTED.to_string(),
            })
    }
}

/// No frontend could take a command: none has subscribed, or its
/// webview is gone.
#[derive(Debug, PartialEq, Eq)]
pub struct NotConnected;

const NOT_CONNECTED: &str = "launcher frontend is not connected";

#[cfg(test)]
pub(crate) mod test_channels {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use tauri::ipc::{Channel, InvokeResponseBody};

    use super::ControlCommand;

    /// The JSON text of a message the backend sent through a channel.
    pub(crate) fn body_json(body: InvokeResponseBody) -> String {
        match body {
            InvokeResponseBody::Json(json) => json,
            InvokeResponseBody::Raw(_) => panic!("control commands are sent as JSON"),
        }
    }

    /// A frontend stand-in that records every command it receives.
    pub(crate) fn recording() -> (Channel<ControlCommand>, std::sync::Arc<Mutex<Vec<String>>>) {
        let received = std::sync::Arc::new(Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&received);
        let channel = Channel::new(move |body| {
            sink.lock().expect("test lock").push(body_json(body));
            Ok(())
        });
        (channel, received)
    }

    /// A channel whose webview is gone for the first send and answers
    /// every later one, so a test can tell whether a failed channel was
    /// kept.
    pub(crate) fn failing_once() -> Channel<ControlCommand> {
        let failed = AtomicBool::new(false);
        Channel::new(move |_| {
            if failed.swap(true, Ordering::SeqCst) {
                Ok(())
            } else {
                Err(tauri::Error::WebviewNotFound)
            }
        })
    }
}

#[cfg(test)]
mod channel_tests {
    use std::sync::Arc;

    use tauri::ipc::Channel;

    use super::test_channels::{failing_once, recording};
    use super::*;

    #[test]
    fn send_without_a_subscriber_is_not_connected() {
        let state = ControlChannelState::new();
        assert_eq!(state.send(ControlCommand::Dismiss), Err(NotConnected));
    }

    #[test]
    fn a_failing_send_is_not_connected_and_clears_the_channel() {
        let state = ControlChannelState::new();
        state.set(failing_once());
        assert_eq!(state.send(ControlCommand::Dismiss), Err(NotConnected));
        // The channel would answer this time; only a cleared one fails.
        assert_eq!(state.send(ControlCommand::Dismiss), Err(NotConnected));
    }

    #[test]
    fn a_channel_set_during_a_failing_send_survives() {
        let state = Arc::new(ControlChannelState::new());
        let (fresh, received) = recording();
        let resubscriber = Arc::clone(&state);
        let fresh = Mutex::new(Some(fresh));
        // A page that reloads while a command to the old one is on its
        // way: the new page subscribes before the old send fails.
        state.set(Channel::new(move |_| {
            if let Some(channel) = fresh.lock().expect("test lock").take() {
                resubscriber.set(channel);
            }
            Err(tauri::Error::WebviewNotFound)
        }));

        assert_eq!(state.send(ControlCommand::Dismiss), Err(NotConnected));
        assert_eq!(state.send(ControlCommand::Dismiss), Ok(()));
        assert_eq!(
            *received.lock().expect("test lock"),
            vec![r#"{"type":"dismiss"}"#.to_string()]
        );
    }

    #[test]
    fn send_through_a_channel_delivers_the_command() {
        let state = ControlChannelState::new();
        let (channel, received) = recording();
        state.set(channel);
        assert_eq!(
            state.send(ControlCommand::SetQuery {
                text: "firefox".into()
            }),
            Ok(())
        );
        assert_eq!(
            *received.lock().expect("test lock"),
            vec![r#"{"type":"setQuery","text":"firefox"}"#.to_string()]
        );
    }

    #[test]
    fn is_subscribed_follows_set_and_a_failed_send() {
        let state = ControlChannelState::new();
        assert!(!state.is_subscribed());
        state.set(failing_once());
        assert!(state.is_subscribed());
        let _ = state.send(ControlCommand::Dismiss);
        assert!(!state.is_subscribed());
    }

    #[test]
    fn deliver_maps_an_undelivered_command_to_invalid_state() {
        let state = ControlChannelState::new();
        let error = state
            .deliver(ControlCommand::Dismiss)
            .expect_err("no frontend is subscribed");
        assert_eq!(error.code(), -1);
        assert_eq!(error.message(), "launcher frontend is not connected");
    }
}
