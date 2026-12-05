// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the renderer tells the owner of a tree about the last frame: where
//! each actionable was laid out, which rows of a list or grid were in view
//! and in how many columns, the scroll handle of each scrolling `div`, list
//! and grid, the box of each image, and the focus handle of each tab stop
//! and of each markdown link. The owner reads it between frames, when a key
//! comes in: the neighbour search of [`super::stops`] takes the bounds, the
//! index walk the columns, a page key the rows in view, Ctrl+D and Ctrl+U a
//! list's rows or a handle, the image decoder the boxes and Tab the focus
//! handles. Which stop has the focus is asked of the handles when the owner
//! reads, not recorded while the frame draws.
//!
//! Every entry is keyed by the node's path, the one [`super::stops`] names
//! the stop by. A frame starts the report over, so a node that is no
//! longer drawn leaves no entry behind.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::ops::Range;
use std::rc::Rc;

use gpui::{App, Bounds, FocusHandle, Pixels, ScrollHandle, SharedString, Window};
use torchsnap_ui_kit::primitives::ImageSource;
use torchsnap_ui_kit::tokens::ImageFit;

use super::collection::RowScroll;
use crate::scroll::handle_steps;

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

/// Where an image was drawn in the last frame.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageFrame {
    pub path: SharedString,
    pub source: ImageSource,
    pub fit: ImageFit,
    /// The image's box in window coordinates.
    pub bounds: Bounds<Pixels>,
}

/// The tab stop that has the keyboard focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusedStop {
    /// A tabgroup, a lone actionable, a list or grid, or a scrolling
    /// `div`, by its path.
    Stop(SharedString),
    /// Link `index`, in reading order, of the markdown at `path`.
    Link { path: SharedString, index: usize },
}

#[derive(Default)]
struct Frame {
    bounds: HashMap<SharedString, Bounds<Pixels>>,
    collections: HashMap<SharedString, CollectionFrame>,
    scrollers: HashMap<SharedString, ScrollHandle>,
    rows: HashMap<SharedString, RowScroll>,
    images: Vec<ImageFrame>,
    focus: HashMap<SharedString, FocusHandle>,
    /// The focus handle of every markdown link: the markdown's path, the
    /// link's index in reading order and its handle.
    links: Vec<(SharedString, usize, FocusHandle)>,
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
            .field("images", &frame.images.len())
            .field("focus", &frame.focus.len())
            .field("links", &frame.links.len())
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
    /// a list's excerpt.
    pub fn bounds_of<'p>(
        &self,
        paths: impl IntoIterator<Item = &'p str>,
    ) -> Option<Vec<Bounds<Pixels>>> {
        let frame = self.0.borrow();
        paths
            .into_iter()
            .map(|path| frame.bounds.get(path).copied())
            .collect()
    }

    /// How the list or grid at `path` was laid out.
    pub fn collection(&self, path: &str) -> Option<CollectionFrame> {
        self.0.borrow().collections.get(path).cloned()
    }

    /// The scroll handle of the scrolling `div`, or of the list or grid,
    /// at `path`. Scrolling it moves the node in the next frame; a list or
    /// grid then rests at the row nearest to where it was moved.
    pub fn scroll_handle(&self, path: &str) -> Option<ScrollHandle> {
        self.0.borrow().scrollers.get(path).cloned()
    }

    /// Scrolls the node at `path` by half a page from outside, down for
    /// `down`, as the search field's Ctrl+D and Ctrl+U do. A list or grid
    /// moves by half the rows its viewport holds whole, rounded down and
    /// at least one, and rests as scrolled that way: after a move down with
    /// its bottom row whole at the bottom, after a move up with its top row
    /// at the top. A scrolling `div` has no rows and moves by half its
    /// height. A node the last frame did not draw stays.
    pub fn scroll_half_page(&self, path: &str, down: bool, cx: &mut App) {
        let (rows, handle) = {
            let frame = self.0.borrow();
            (
                frame.rows.get(path).cloned(),
                frame.scrollers.get(path).cloned(),
            )
        };
        if let Some(rows) = rows {
            rows.half_page(down, cx);
        } else if let Some(handle) = handle {
            let half = handle_steps::half_page(&handle);
            handle_steps::scroll_by(&handle, if down { half } else { -half });
        }
    }

    /// The images drawn, in tree order, each with its box.
    pub fn images(&self) -> Vec<ImageFrame> {
        self.0.borrow().images.clone()
    }

    /// The focus handle of the tab stop at `path`: a tabgroup, a lone
    /// actionable, a list or grid, or a scrolling `div`. Focusing it moves
    /// the keyboard focus there.
    pub fn focus(&self, path: &str) -> Option<FocusHandle> {
        self.0.borrow().focus.get(path).cloned()
    }

    /// The tab stop that has the keyboard focus in `window`, if one of the
    /// tree's has. The handles are the last frame's, the focus is read now,
    /// so a stop that took the focus since that frame is found.
    pub fn focused_stop(&self, window: &Window) -> Option<FocusedStop> {
        let frame = self.0.borrow();
        if let Some((path, index, _)) = frame
            .links
            .iter()
            .find(|(_, _, handle)| handle.is_focused(window))
        {
            return Some(FocusedStop::Link {
                path: path.clone(),
                index: *index,
            });
        }
        frame
            .focus
            .iter()
            .find(|(_, handle)| handle.is_focused(window))
            .map(|(path, _)| FocusedStop::Stop(path.clone()))
    }

    /// Records how the list or grid at `path` was laid out, as a frame
    /// would, for a test of an owner.
    #[cfg(any(test, feature = "test-support"))]
    pub fn record_collection(&self, path: impl Into<SharedString>, collection: CollectionFrame) {
        self.collection_drawn(path.into(), collection);
    }

    /// Records where the actionable at `path` was laid out, as a frame
    /// would, for a test of an owner.
    #[cfg(any(test, feature = "test-support"))]
    pub fn record_bounds(&self, path: impl Into<SharedString>, bounds: Bounds<Pixels>) {
        self.laid_out(path.into(), bounds);
    }

    /// The paths of every stop that took a focus handle in the last frame.
    #[cfg(test)]
    pub(super) fn stop_paths(&self) -> Vec<SharedString> {
        self.0.borrow().focus.keys().cloned().collect()
    }

    // The renderer's side.

    pub(super) fn start_frame(&self) {
        let mut frame = self.0.borrow_mut();
        frame.bounds.clear();
        frame.collections.clear();
        frame.scrollers.clear();
        frame.rows.clear();
        frame.images.clear();
        frame.focus.clear();
        frame.links.clear();
    }

    pub(super) fn image_drawn(&self, image: ImageFrame) {
        self.0.borrow_mut().images.push(image);
    }

    pub(super) fn stop_drawn(&self, path: SharedString, handle: FocusHandle) {
        self.0.borrow_mut().focus.insert(path, handle);
    }

    pub(super) fn link_drawn(&self, path: SharedString, index: usize, handle: FocusHandle) {
        self.0.borrow_mut().links.push((path, index, handle));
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

    pub(super) fn rows_drawn(&self, path: SharedString, rows: RowScroll) {
        self.0.borrow_mut().rows.insert(path, rows);
    }
}
