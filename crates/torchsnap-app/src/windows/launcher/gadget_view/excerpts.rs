// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The excerpts of a view's long lists and grids that the launcher asks the
//! host for, one collection at a time by its key path.
//!
//! A collection whose excerpt holds all its items needs no further one. Of
//! the others, the last frame tells which items are in view; when they come
//! within half a page of an edge of what the tree holds that is not the
//! collection's own edge, the launcher asks for a page above and below
//! them, unless the excerpt it asked for last still covers them.

use std::collections::HashMap;

use torchsnap_ui::primitive::report::FrameReport;

use crate::ports::launcher::{CollectionEntry, CollectionExcerpt};

/// What the launcher asked of one collection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Asked {
    /// The excerpt asked for last and not yet answered.
    excerpt: Option<(u32, u32)>,
    /// The last excerpt the gadget sent held fewer items than the one asked
    /// for, though the collection has them: the next ask leaves out the page
    /// above the visible items.
    short: bool,
}

/// The excerpts asked of an open view's collections, by key path.
#[derive(Debug, Default)]
pub(in crate::windows::launcher) struct CollectionAsks {
    asked: HashMap<String, Asked>,
}

impl CollectionAsks {
    /// A query changed: the host starts every collection at the top, and
    /// nothing asked before counts.
    pub(in crate::windows::launcher) fn clear(&mut self) {
        self.asked.clear();
    }

    /// A tree arrived: each collection's excerpt asked for is answered, and
    /// one that came with fewer items than asked is marked short.
    pub(in crate::windows::launcher) fn answered(&mut self, collections: &[CollectionEntry]) {
        for collection in collections {
            let Some(asked) = self.asked.get_mut(&collection.key_path) else {
                continue;
            };
            asked.short = asked.excerpt.is_some_and(|(start, count)| {
                let expected = count.min(collection.total.saturating_sub(start));
                collection.sent < expected
            });
            asked.excerpt = None;
        }
        // A collection the tree no longer has asks from scratch if it
        // comes back.
        self.asked.retain(|key_path, _| {
            collections
                .iter()
                .any(|collection| &collection.key_path == key_path)
        });
    }

    /// The excerpts the visible items of the last frame need. `root` is the
    /// first segment of the renderer's paths, and `selected` gives the key
    /// selected in a collection, by its key path.
    pub(in crate::windows::launcher) fn asks(
        &mut self,
        collections: &[CollectionEntry],
        report: &FrameReport,
        root: &str,
        selected: impl Fn(&str) -> Option<String>,
    ) -> Vec<CollectionExcerpt> {
        let mut excerpts = Vec::new();
        for collection in collections {
            // The excerpt holds all the collection's items.
            if collection.sent >= collection.total {
                continue;
            }
            let Some(frame) = report.collection(&format!("{root}{}", collection.path)) else {
                continue;
            };
            let visible = frame.visible;
            if visible.is_empty() {
                continue;
            }
            let held = collection.offset..collection.offset + collection.sent;
            let total = collection.total;
            let page = u32::try_from(visible.len()).unwrap_or(u32::MAX).max(1);
            let near_start = held.start > 0 && visible.start < held.start + page / 2;
            let near_end = held.end < total && visible.end + page / 2 > held.end;
            if !near_start && !near_end {
                continue;
            }
            let asked = self.asked.entry(collection.key_path.clone()).or_default();
            // Scrolling on while the host works on the last ask must not
            // ask again for every point the collection moves.
            let needed =
                visible.start.saturating_sub(page / 2)..(visible.end + page / 2).min(total);
            if let Some((start, count)) = asked.excerpt
                && start <= needed.start
                && needed.end <= start + count
            {
                continue;
            }
            // After a short excerpt the gadget sends fewer items than asked,
            // so a page above the visible ones would push the last of them
            // out again; the ask starts at the first visible item.
            let start = if asked.short {
                visible.start
            } else {
                visible.start.saturating_sub(page)
            };
            let count = page.saturating_mul(3);
            // An ask from the first visible item never covers the half
            // page above it, so the same items in the next frame would ask
            // the same excerpt again while the host works on it.
            if asked.excerpt == Some((start, count)) {
                continue;
            }
            asked.excerpt = Some((start, count));
            excerpts.push(CollectionExcerpt {
                key_path: collection.key_path.clone(),
                start,
                count,
                selected: selected(&collection.key_path),
                visible,
            });
        }
        excerpts
    }
}

#[cfg(test)]
#[path = "excerpts_tests.rs"]
mod tests;
