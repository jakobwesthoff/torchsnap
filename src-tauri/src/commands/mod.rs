// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Search Module
//
// Tauri commands for searching catalog entries and executing
// actions. The `search` command streams results over a Tauri
// channel for progressive rendering on the frontend.
// =========================================================

pub use torchsnap_core::commands::types;

use std::sync::Arc;

use tauri::State;
use tauri::ipc::Channel;

use crate::gadget_host::GadgetHost;
use crate::host::HostServices;
use crate::sinks::{MessageSink, ResultSink, SinkClosed};
use serde_json::Value;
use types::{PostAction, SearchMessage, Slot};

/// A webview `Channel` as a core sink. A newtype, because the sink
/// traits and `Channel` both belong to other crates.
pub struct ChannelSink<T: serde::Serialize>(pub Channel<T>);

impl ResultSink for ChannelSink<SearchMessage> {
    fn send(&self, message: SearchMessage) -> Result<(), SinkClosed> {
        self.0.send(message).map_err(|_| SinkClosed)
    }
}

impl MessageSink for ChannelSink<Value> {
    fn send(&self, value: Value) -> Result<(), SinkClosed> {
        self.0.send(value).map_err(|_| SinkClosed)
    }
}

/// Search all registered gadgets and stream results to the
/// frontend as they become available.
#[tauri::command]
pub async fn search(
    query: String,
    on_results: Channel<SearchMessage>,
    state: State<'_, Arc<GadgetHost>>,
) -> Result<(), String> {
    state.search(&query, &ChannelSink(on_results)).await;
    Ok(())
}

/// Run the action in `slot` of a specific entry, routing its
/// command to the gadget that owns the entry. Returns the gadget's
/// `PostAction` so the frontend can decide whether to dismiss the
/// launcher.
///
/// `async fn` + `spawn_blocking` is required, not stylistic: a
/// synchronous `#[tauri::command]` runs on Tauri's IPC blocking
/// thread, which has no Tokio runtime context. Gadget actions can
/// reach the `http::fetch` host import, which requires
/// `Handle::current()` for reqwest's internal machinery.
/// `spawn_blocking` puts the call on a Tokio worker that satisfies
/// that precondition. See the comment on `GadgetHost::execute`.
#[tauri::command]
pub async fn search_execute(
    source: String,
    entry_id: String,
    slot: Slot,
    state: State<'_, Arc<GadgetHost>>,
    services: State<'_, Arc<dyn HostServices>>,
) -> Result<PostAction, String> {
    let host = Arc::clone(&state);
    let services = Arc::clone(&services);
    tokio::task::spawn_blocking(move || {
        host.execute(&source, &entry_id, slot, &*services)
            .map_err(|e| format!("{e:#}"))
    })
    .await
    .expect("search_execute task must not panic")
}

/// Send a custom message to a gadget and optionally receive
/// streamed updates over the channel.
///
/// This command is async so that the blocking gadget handler runs
/// on a Tokio `spawn_blocking` thread rather than the main thread.
/// This is necessary because gadget handlers may perform HTTP
/// requests (e.g. the bangs gadget's "refresh"), which require a
/// Tokio runtime context (`Handle::current()`) for reqwest's
/// internal async machinery.
#[tauri::command]
pub async fn gadget_message(
    source: String,
    method: String,
    payload: Value,
    channel: Channel<Value>,
    state: State<'_, Arc<GadgetHost>>,
) -> Result<Value, String> {
    let host = Arc::clone(&state);
    tokio::task::spawn_blocking(move || {
        // Format the outermost error only (not the full anyhow
        // chain) so the JS Promise rejection sees a clean
        // gadget-level message instead of bridge-internal
        // context labels. The full chain still appears in host
        // logs for debugging.
        host.handle_message(&source, &method, payload, Arc::new(ChannelSink(channel)))
            .map_err(|e| format!("{e}"))
    })
    .await
    .expect("gadget message task must not panic")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_sink_forwards_to_an_open_channel() {
        let sink = ChannelSink(Channel::<Value>::new(|_| Ok(())));

        assert_eq!(MessageSink::send(&sink, Value::Null), Ok(()));
    }

    #[test]
    fn a_channel_sink_reports_a_channel_whose_webview_is_gone() {
        let sink = ChannelSink(Channel::<SearchMessage>::new(|_| {
            Err(tauri::Error::WebviewNotFound)
        }));

        assert_eq!(
            ResultSink::send(&sink, SearchMessage::Done),
            Err(SinkClosed)
        );
    }
}
