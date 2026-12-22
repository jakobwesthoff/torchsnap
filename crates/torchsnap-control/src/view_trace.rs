// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// View trace
//
// What the `view.trace` method reports: the steps a keystroke passes
// through in a gadget view, stamped by the host on its monotonic
// clock. The host stamps into a `Ring`; a client reads the steps it has
// not seen with a cursor.
// =========================================================

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// A point on a gadget view's round trip. The wire name is the
/// `snake_case` form;
/// <https://docs.torchsnap.app/control-api/commands/#viewtrace> says what
/// each step means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// The search field's text changed, from a key or from `query`.
    TextChanged,
    /// The launcher asked the gadget to open the view.
    OpenSent,
    /// The launcher handed a query to the open view's session.
    QuerySent,
    /// The task that forwards the gadget lane's answers took one off the
    /// lane's channel, before the launcher saw it.
    LaneReplied,
    /// The launcher took the tree of an update.
    TreeReceived,
    /// The launcher started to build a frame that shows a view.
    PanelStarted,
    /// Every element of the view's tree is laid out in a frame, before
    /// the frame is painted.
    Prepainted,
    /// The launcher asked the gadget for an excerpt of a long list or
    /// grid.
    ExcerptAsked,
}

/// What a step knows beyond its kind. Fields a step has no use for stay
/// `None` and are left out of the answer.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Detail {
    /// The tree version, for the steps that concern a tree.
    pub version: Option<u64>,
    /// The query text, for `text_changed`, `open_sent` and `query_sent`.
    pub query: Option<String>,
    /// How many items the first list or grid of the tree holds, in all.
    pub total: Option<u32>,
    /// How many of them came with the tree, so are cells it can draw.
    pub sent: Option<u32>,
    /// The first item of an asked excerpt.
    pub first: Option<u32>,
    /// The number of items of an asked excerpt.
    pub count: Option<u32>,
}

/// One recorded step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// The step's place in the order of all steps of the process, from 1.
    /// A client passes the highest one it has seen as `since`.
    pub seq: u64,
    /// Microseconds on the app's monotonic clock since its first step, so
    /// a client subtracts two stamps without a clock of its own.
    pub at_us: u64,
    pub step: Step,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub version: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub total: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub sent: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub first: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub count: Option<u32>,
}

/// The answer of `view.trace`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// The steps after `since`, oldest first.
    pub events: Vec<Event>,
    /// The `since` of the next call: the `seq` of the newest step
    /// recorded, whether or not `events` holds it.
    pub next: u64,
    /// How many steps after `since` were pushed out of the ring before
    /// this call could return them.
    pub dropped: u64,
}

/// A `since` that names a step not recorded yet, which a cursor of this
/// process never does. A client holds one from an earlier run of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorAhead {
    pub since: u64,
    pub newest: u64,
}

/// The longest query text a step keeps, in characters. A pasted text can
/// be any length and the ring holds a copy per step, so without a cut
/// the ring's memory would follow the longest paste. The beginning is
/// what a reader matches a step against.
pub const QUERY_LIMIT: usize = 256;

/// The newest steps, bounded: a step pushes the oldest out once the ring
/// is full.
#[derive(Debug)]
pub struct Ring {
    capacity: usize,
    events: VecDeque<Event>,
    /// The `seq` of the newest step ever recorded. It outlives `clear`, so
    /// a cursor handed out before stays valid.
    newest: u64,
}

impl Ring {
    pub const fn new(capacity: usize) -> Self {
        Self {
            capacity,
            events: VecDeque::new(),
            newest: 0,
        }
    }

    pub fn push(&mut self, at_us: u64, step: Step, detail: Detail) {
        if self.events.len() == self.capacity {
            self.events.pop_front();
        }
        self.newest += 1;
        self.events.push_back(Event {
            seq: self.newest,
            at_us,
            step,
            version: detail.version,
            query: detail.query.map(|mut query| {
                // Cut on a character boundary, so a multi-byte character
                // is kept whole or not at all.
                // `truncate` keeps the allocation, so the rest is given
                // back with `shrink_to_fit`.
                if let Some((end, _)) = query.char_indices().nth(QUERY_LIMIT) {
                    query.truncate(end);
                    query.shrink_to_fit();
                }
                query
            }),
            total: detail.total,
            sent: detail.sent,
            first: detail.first,
            count: detail.count,
        });
    }

    /// Forgets the steps kept. The numbering goes on.
    pub fn clear(&mut self) {
        self.events.clear();
    }

    /// The steps after `since` (all kept ones for `None`).
    pub fn read(&self, since: Option<u64>) -> Result<Answer, CursorAhead> {
        let since = since.unwrap_or(0);
        if since > self.newest {
            return Err(CursorAhead {
                since,
                newest: self.newest,
            });
        }
        // Steps are numbered without a gap, so what lies between `since`
        // and the oldest step kept is exactly what the ring dropped.
        let oldest_kept = self.events.front().map_or(self.newest + 1, |e| e.seq);
        Ok(Answer {
            events: self
                .events
                .iter()
                .filter(|event| event.seq > since)
                .cloned()
                .collect(),
            next: self.newest,
            dropped: oldest_kept.saturating_sub(since + 1),
        })
    }
}

#[cfg(test)]
#[path = "view_trace_tests.rs"]
mod tests;
