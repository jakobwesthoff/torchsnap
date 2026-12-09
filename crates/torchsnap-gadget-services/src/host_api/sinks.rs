// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Sinks
//
// Where search results go is the host's business: `torchsnap-app`
// forwards them to the launcher's model. This trait is the whole
// contract the core has with it. A send fails once the receiving side
// is gone, and the core treats that as "stop sending", never as an
// error to surface.
// =========================================================

use crate::host_api::commands::types::SearchMessage;

/// The receiving side of a sink is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the receiving side of the sink is closed")]
pub struct SinkClosed;

/// Receives the messages of one search: result batches while it runs,
/// then `SearchMessage::Done`.
pub trait ResultSink: Send + Sync {
    fn send(&self, message: SearchMessage) -> Result<(), SinkClosed>;
}

impl<F> ResultSink for F
where
    F: Fn(SearchMessage) -> Result<(), SinkClosed> + Send + Sync,
{
    fn send(&self, message: SearchMessage) -> Result<(), SinkClosed> {
        self(message)
    }
}

#[cfg(test)]
#[path = "sinks_tests.rs"]
mod tests;
