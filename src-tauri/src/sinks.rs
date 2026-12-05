// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Sinks
//
// Where search results and gadget messages go is the host's
// business: a webview channel in the Tauri app, a view model in a
// native launcher. These traits are the whole contract the core has
// with them. A send fails once the receiving side is gone, and the
// core treats that as "stop sending", never as an error to surface.
// =========================================================

use crate::commands::types::SearchMessage;

/// The receiving side of a sink is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the receiving side of the sink is closed")]
pub struct SinkClosed;

/// Receives the messages of one search: result batches while it runs,
/// then `SearchMessage::Done`.
pub trait ResultSink: Send + Sync {
    fn send(&self, message: SearchMessage) -> Result<(), SinkClosed>;
}

/// Receives the values a gadget streams back after a
/// `Gadget::handle_message` call. Gadgets may keep the sink to push
/// later updates, so it is shared.
pub trait MessageSink: Send + Sync {
    fn send(&self, value: serde_json::Value) -> Result<(), SinkClosed>;
}

impl<F> ResultSink for F
where
    F: Fn(SearchMessage) -> Result<(), SinkClosed> + Send + Sync,
{
    fn send(&self, message: SearchMessage) -> Result<(), SinkClosed> {
        self(message)
    }
}

impl<F> MessageSink for F
where
    F: Fn(serde_json::Value) -> Result<(), SinkClosed> + Send + Sync,
{
    fn send(&self, value: serde_json::Value) -> Result<(), SinkClosed> {
        self(value)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[test]
    fn a_closure_is_a_result_sink() {
        let received = Arc::new(Mutex::new(Vec::new()));
        let sink_log = Arc::clone(&received);
        let sink = move |message: SearchMessage| {
            sink_log.lock().expect("not poisoned").push(message);
            Ok(())
        };

        ResultSink::send(&sink, SearchMessage::Done).expect("sink is open");

        assert_eq!(received.lock().expect("not poisoned").len(), 1);
    }

    #[test]
    fn a_closure_is_a_message_sink_that_can_report_closure() {
        let sink: Arc<dyn MessageSink> = Arc::new(|_: serde_json::Value| Err(SinkClosed));

        assert_eq!(sink.send(serde_json::Value::Null), Err(SinkClosed));
    }
}
