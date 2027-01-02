// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The share of the log file a gadget can take (ADR 0040). The app keeps
//! ten files of 5 MiB, and a gadget that logs in a loop, or that triggers
//! a warning of the host at will, must not push the host's own records
//! out of them.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::record::Level;

/// Lines one gadget may add to the file per window and class. A person
/// reading the file needs a line or two per problem, and 600 per minute
/// is more than a healthy gadget writes.
pub const FILE_LINES_PER_WINDOW: u32 = 600;

/// Bytes one gadget may add per window and class, each line counted with
/// its [`LINE_OVERHEAD`]. With the two classes and the edge of a fixed
/// window (twice the budget around a boundary) a gadget writes at most
/// four budgets a minute, which takes more than half an hour to replace
/// [`FILE_RETAINED_BYTES`].
pub const MAX_FILE_BYTES_PER_WINDOW: usize = 320 * 1024;

/// What a line costs besides its message and fields: the time, the level,
/// the source and the separators. A line can be up to 195 bytes longer
/// than the text the limiter sees, so every line is charged this much.
pub const LINE_OVERHEAD: usize = 200;

/// What a line costs against the limit: [`LINE_OVERHEAD`] and the bytes of
/// its message, its fields and its duration as the line writes them.
pub fn line_cost(message: &str, fields: &[(String, String)], duration: Option<&str>) -> usize {
    let fields: usize = fields
        .iter()
        .map(|(key, value)| " ".len() + key.len() + "=".len() + value.len())
        .sum();
    let duration = duration.map_or(0, |text| " duration=".len() + text.len());
    LINE_OVERHEAD + message.len() + fields + duration
}

/// The new text it takes to rotate a host line out of the log file. The
/// app keeps ten files of 5 MiB, and a line written at the end of the
/// current file survives nine more rotations: 45 MiB.
pub const FILE_RETAINED_BYTES: usize = 9 * 5 * 1024 * 1024;

/// The length of a window.
pub const FILE_WINDOW: Duration = Duration::from_secs(60);

/// What a gadget's record counts against: what the gadget writes itself,
/// and what the host writes about a call the gadget makes at will.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum LimitClass {
    Guest,
    Provoked,
}

/// The targets under which the host warns about a gadget's answers: an
/// effect or a catalog it refuses, what its lane and its view trees got
/// wrong, and the icons of its search rows. The gadget causes these with
/// every call it likes.
const ANSWER_TARGETS: [&str; 5] = [
    "gadget.effect",
    "gadget.catalog",
    "gadget.lane",
    "gadget.ui",
    "gadget.search",
];

/// Whether a host record about a gadget is one the gadget can cause as
/// often as it likes: any record of a capability call, and the warnings and
/// lower records about its answers. Errors under [`ANSWER_TARGETS`] are
/// failed calls, such as a trap, and stay unlimited.
pub(super) fn caused_at_will(target: &str, level: Level) -> bool {
    target.starts_with("gadget.cap.") || (level != Level::Error && ANSWER_TARGETS.contains(&target))
}

/// What the limiter says about one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Admit {
    /// The line goes into the file. `resumed` is the number of lines the
    /// bucket dropped in the window before, reported once.
    Admitted { resumed: u32 },
    /// The first line over the budget of this window: dropped, and the
    /// file gets one note.
    FirstDropped,
    /// Another line over the budget: dropped.
    Dropped,
}

struct Bucket {
    window_start: Instant,
    lines: u32,
    bytes: usize,
    dropped: u32,
}

#[derive(Default)]
pub(super) struct FileLimiter {
    buckets: HashMap<(String, LimitClass, bool), Bucket>,
}

impl FileLimiter {
    /// Counts a line of `bytes` bytes of `gadget` at `now`. Warnings and
    /// errors (`important`) have a budget apart from the lines below them,
    /// so a verbose level does not push a gadget's errors out. The buckets
    /// are bounded by the installed gadgets, since a gadget id is the key.
    pub(super) fn admit(
        &mut self,
        gadget: &str,
        class: LimitClass,
        important: bool,
        bytes: usize,
        now: Instant,
    ) -> Admit {
        let bucket = self
            .buckets
            .entry((gadget.to_owned(), class, important))
            .or_insert_with(|| Bucket {
                window_start: now,
                lines: 0,
                bytes: 0,
                dropped: 0,
            });
        let mut resumed = 0;
        if now.duration_since(bucket.window_start) >= FILE_WINDOW {
            resumed = bucket.dropped;
            *bucket = Bucket {
                window_start: now,
                lines: 0,
                bytes: 0,
                dropped: 0,
            };
        }
        // The first line of a window always fits, so a line longer than the
        // byte budget is not lost for good.
        let fits = bucket.lines < FILE_LINES_PER_WINDOW
            && (bucket.bytes == 0 || bucket.bytes + bytes <= MAX_FILE_BYTES_PER_WINDOW);
        if fits {
            bucket.lines += 1;
            bucket.bytes += bytes;
            return Admit::Admitted { resumed };
        }
        bucket.dropped += 1;
        if bucket.dropped == 1 {
            Admit::FirstDropped
        } else {
            Admit::Dropped
        }
    }
}

#[cfg(test)]
#[path = "file_limit_tests.rs"]
mod tests;
