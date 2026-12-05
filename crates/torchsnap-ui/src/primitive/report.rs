// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the renderer tells the owner of a tree about the last frame: where
//! each actionable was laid out, which rows of a list or grid were in view
//! and in how many columns, and the scroll handle of each scrolling `div`.
//! The owner reads it between frames, when a key comes in: the neighbour
//! search of [`super::stops`] takes the bounds, the index walk the
//! columns, a page key the rows in view, and Ctrl+D and Ctrl+U a handle.
//!
//! Every entry is keyed by the node's path, the one [`super::stops`] names
//! the stop by. A frame starts the report over, so a node that is no
//! longer drawn leaves no entry behind.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::ops::Range;
use std::rc::Rc;

use gpui::{Bounds, Pixels, ScrollHandle, SharedString};

/// How a virtual list or grid was laid out in the last frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionFrame {
    /// Items per row: 1 for a list, the columns that fit for a grid.
    pub columns: u32,
    /// The items whose rows reach into the viewport, by their index in the
    /// whole collection. Empty before the first layout gave the collection
    /// a size.
    pub visible: Range<u32>,
}

#[derive(Default)]
struct Frame {
    bounds: HashMap<SharedString, Bounds<Pixels>>,
    collections: HashMap<SharedString, CollectionFrame>,
    scrollers: HashMap<SharedString, ScrollHandle>,
}

/// The report of the last frame of one tree, shared between the renderer,
/// which fills it while it draws, and the owner, which reads it. Cloning
/// it shares the same report.
#[derive(Clone, Default)]
pub struct FrameReport(Rc<RefCell<Frame>>);

impl fmt::Debug for FrameReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let frame = self.0.borrow();
        f.debug_struct("FrameReport")
            .field("bounds", &frame.bounds.len())
            .field("collections", &frame.collections.len())
            .field("scrollers", &frame.scrollers.len())
            .finish()
    }
}

impl FrameReport {
    /// Where the actionable at `path` shows its child, in window
    /// coordinates.
    pub fn bounds(&self, path: &str) -> Option<Bounds<Pixels>> {
        self.0.borrow().bounds.get(path).copied()
    }

    /// The bounds of the actionables at `paths`, in their order, or `None`
    /// when one of them was not laid out, such as a member scrolled out of
    /// a list's window.
    pub fn bounds_of(&self, paths: &[SharedString]) -> Option<Vec<Bounds<Pixels>>> {
        let frame = self.0.borrow();
        paths
            .iter()
            .map(|path| frame.bounds.get(path).copied())
            .collect()
    }

    /// How the list or grid at `path` was laid out.
    pub fn collection(&self, path: &str) -> Option<CollectionFrame> {
        self.0.borrow().collections.get(path).cloned()
    }

    /// The scroll handle of the scrolling `div` at `path`. Scrolling it
    /// moves the `div` in the next frame.
    pub fn scroll_handle(&self, path: &str) -> Option<ScrollHandle> {
        self.0.borrow().scrollers.get(path).cloned()
    }

    // The renderer's side.

    pub(super) fn start_frame(&self) {
        let mut frame = self.0.borrow_mut();
        frame.bounds.clear();
        frame.collections.clear();
        frame.scrollers.clear();
    }

    pub(super) fn laid_out(&self, path: SharedString, bounds: Bounds<Pixels>) {
        self.0.borrow_mut().bounds.insert(path, bounds);
    }

    pub(super) fn collection_drawn(&self, path: SharedString, collection: CollectionFrame) {
        self.0.borrow_mut().collections.insert(path, collection);
    }

    pub(super) fn scroller_drawn(&self, path: SharedString, handle: ScrollHandle) {
        self.0.borrow_mut().scrollers.insert(path, handle);
    }
}
