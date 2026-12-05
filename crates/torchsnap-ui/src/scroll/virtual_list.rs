// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `VirtualList` over GPUI's `list`.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, ElementId, EventEmitter, FollowMode, InteractiveElement, IntoElement,
    ListAlignment, ListState, ParentElement, Pixels, Render, SharedString, Styled, Window, canvas,
    div, list, prelude::FluentBuilder, px,
};

use super::child_id;
use super::scrollbar::{Metrics, Scrollbar, ScrollbarVisibility, TRACK_WIDTH, reserves_strip};
use super::source::ScrollSource;
use crate::a11y::{Accessible, Role};

// =========================================================
// Rows that arrived while scrolled up
// =========================================================

/// Counts the rows that arrived below the viewport while the user read
/// further up, so the list can offer a way back.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TailTracker {
    pending: usize,
}

impl TailTracker {
    /// Rows that arrived while the view was not at the tail.
    pub fn pending(&self) -> usize {
        self.pending
    }

    /// Records `count` new rows. Returns the new pending total when the
    /// list was not following the tail and so the rows are out of sight.
    pub fn rows_appended(&mut self, count: usize, following: bool) -> Option<usize> {
        if count == 0 || following {
            return None;
        }
        self.pending += count;
        Some(self.pending)
    }

    /// The view reached the tail again. True when rows were pending, so the
    /// "new rows" hint can go.
    pub fn reached_tail(&mut self) -> bool {
        std::mem::take(&mut self.pending) > 0
    }

    /// Forgets every pending row, for a list that was replaced.
    pub fn clear(&mut self) {
        self.pending = 0;
    }
}

// =========================================================
// The list
// =========================================================

/// What a list reports to the view that owns it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualListEvent {
    /// Rows arrived below the viewport while the user was scrolled up.
    /// `pending` counts every such row since the view left the tail.
    RowsBelow { pending: usize },
    /// The view is at the tail again, by scrolling or `jump_to_tail`.
    TailReached,
}

/// The list a reader walks through.
fn list_accessible(label: &SharedString) -> Accessible {
    Accessible::labelled(Role::List, label.clone())
}

/// Row `ix` (counted from 0) of `count`, as a reader announces it.
fn row_accessible(ix: usize, count: usize) -> Accessible {
    Accessible::new(Role::ListItem).in_set(ix + 1, count)
}

/// Draws the row at an index.
type RenderRow = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;

/// A scrolling list of many rows that renders only the ones near the
/// viewport, with a scrollbar and optional tail following for logs. The
/// caller keeps it as an entity, feeds it row counts and renders rows
/// through the callback. It does not hold the rows themselves.
pub struct VirtualList {
    id: ElementId,
    /// Rows of any height, measured lazily as they come near the viewport.
    state: ListState,
    count: usize,
    /// The name of the list for assistive technology. Set, the list and
    /// its rows are exposed as nodes.
    label: Option<SharedString>,
    render_row: RenderRow,
    /// The height assumed for variable rows that were not laid out yet.
    estimated_row_height: Pixels,
    /// The list width the estimate was last applied for.
    hinted_width: Pixels,
    follow_tail: bool,
    tail: TailTracker,
}

impl EventEmitter<VirtualListEvent> for VirtualList {}

#[cfg(any(test, feature = "test-support"))]
impl VirtualList {
    /// Counts the rows this list builds from now on, for a test that
    /// bounds the work a change causes. The count includes every row the
    /// list asks for, measured ones that stay off screen too.
    pub fn count_built_rows(&mut self) -> Rc<std::cell::Cell<usize>> {
        let built = Rc::new(std::cell::Cell::new(0));
        let counter = Rc::clone(&built);
        let inner = Rc::clone(&self.render_row);
        self.render_row = Rc::new(move |ix, window, cx| {
            counter.set(counter.get() + 1);
            inner(ix, window, cx)
        });
        built
    }
}

impl VirtualList {
    /// Rows of varying height. A row's height is known only once it was
    /// laid out, so `estimated_row_height` stands in for every other row:
    /// without it the scroll range covers just the rows measured so far and
    /// the scrollbar thumb is far too large on a long list.
    pub fn variable(
        id: impl Into<ElementId>,
        count: usize,
        estimated_row_height: Pixels,
        render_row: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        // Rows within 200 px of the viewport are laid out ahead of time so
        // scrolling does not pop them in.
        let state = ListState::new(count, ListAlignment::Top, px(200.))
            .with_uniform_item_height(estimated_row_height);
        Self {
            id: id.into(),
            state,
            count,
            label: None,
            render_row: Rc::new(render_row),
            estimated_row_height,
            hinted_width: px(0.),
            follow_tail: false,
            tail: TailTracker::default(),
        }
    }

    /// Exposes the list to assistive technology as a list named `label`,
    /// and each row as an item that knows its place ("3 of 120"). The rows
    /// stay the caller's: a row that is a node of its own sits inside its
    /// item.
    #[must_use]
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Keeps the newest row in view while the user has not scrolled up.
    #[must_use]
    pub fn follow_tail(mut self) -> Self {
        self.follow_tail = true;
        self.state.set_follow_mode(FollowMode::Tail);
        self
    }

    /// Content height, viewport height and offset as the scrollbar sees them.
    pub fn metrics(&self) -> Metrics {
        self.state.metrics()
    }

    pub fn row_count(&self) -> usize {
        self.count
    }

    /// Rows that arrived below the viewport since the view left the tail.
    pub fn pending_rows(&self) -> usize {
        self.tail.pending()
    }

    /// Whether new rows scroll into view by themselves.
    pub fn is_following_tail(&self) -> bool {
        self.state.is_following_tail()
    }

    /// `count` rows were added at the end.
    pub fn rows_appended(&mut self, count: usize, cx: &mut Context<Self>) {
        // Whether the view sits at the tail has to be read before the new
        // rows change what the tail is.
        let following = self.is_following_tail();
        let old = self.count;
        self.count += count;
        self.state.splice(old..old, count);
        if self.follow_tail
            && let Some(pending) = self.tail.rows_appended(count, following)
        {
            cx.emit(VirtualListEvent::RowsBelow { pending });
        }
        cx.notify();
    }

    /// The first `count` rows were dropped, for a buffer that discards its
    /// oldest entries. The heights of the remaining rows stay cached.
    pub fn rows_removed_from_start(&mut self, count: usize, cx: &mut Context<Self>) {
        let count = count.min(self.count);
        self.count -= count;
        self.state.splice(0..count, 0);
        cx.notify();
    }

    /// Every row changed, for a new filter or a cleared buffer. Cached
    /// heights are dropped and, when following, the view goes to the tail.
    pub fn reset(&mut self, count: usize, cx: &mut Context<Self>) {
        self.count = count;
        self.state
            .reset_with_uniform_height(count, self.estimated_row_height);
        if self.follow_tail {
            self.state.set_follow_mode(FollowMode::Tail);
        }
        if self.tail.reached_tail() {
            cx.emit(VirtualListEvent::TailReached);
        }
        cx.notify();
    }

    /// Scrolls to the newest row and resumes following.
    pub fn jump_to_tail(&mut self, cx: &mut Context<Self>) {
        if self.follow_tail {
            self.state.set_follow_mode(FollowMode::Tail);
        } else {
            self.state.scroll_to_end();
        }
        if self.tail.reached_tail() {
            cx.emit(VirtualListEvent::TailReached);
        }
        cx.notify();
    }

    /// Scrolls just far enough to show row `ix`. A row that is in view
    /// leaves the list where it is. A list that follows its tail stops
    /// following when `ix` is above the tail, and the rows that arrive
    /// next are counted as pending.
    pub fn scroll_to_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        // A following list snaps back to its end on each layout. Pausing
        // keeps the revealed row in place, and the list resumes by itself
        // if the row is at the end.
        self.state.pause_following_tail();
        self.state.scroll_to_reveal_item(ix);
        cx.notify();
    }

    /// Scrolls by `distance` pixels, down when positive, kept within the
    /// content, for a view that scrolls the list from the keyboard.
    pub fn scroll_by(&mut self, distance: f32, cx: &mut Context<Self>) {
        let metrics = self.metrics();
        let target = (metrics.offset + distance).clamp(0.0, metrics.max_offset());
        self.state.set_offset(target, cx);
        cx.notify();
    }

    /// Every row may have changed height, for a change of the rows' own
    /// layout such as a column that got wider. Heights are measured again
    /// as rows are laid out, and the scroll position stays.
    pub fn rows_changed(&mut self, cx: &mut Context<Self>) {
        self.state.remeasure();
        cx.notify();
    }

    /// Whether row `ix` is in view, so a keyboard selection can tell that it
    /// has to scroll the row back first. A row is in view when it lies
    /// inside the viewport, or, being taller than the viewport, covers part
    /// of it: such a row can never lie inside. A row that was not measured
    /// at or after the scroll top counts as outside, since the list measures
    /// every row it lays out in the viewport. `None` while the list has not
    /// been laid out.
    pub fn row_is_in_view(&self, ix: usize) -> Option<bool> {
        let state = &self.state;
        let viewport = state.viewport_bounds();
        if viewport.size.height <= px(0.) {
            return None;
        }
        if ix < state.logical_scroll_top().item_ix {
            return Some(false);
        }
        let Some(row) = state.bounds_for_item(ix) else {
            return Some(false);
        };
        let overlaps = row.bottom() > viewport.top() && row.top() < viewport.bottom();
        let inside = row.top() >= viewport.top() && row.bottom() <= viewport.bottom();
        let covers = row.size.height > viewport.size.height && overlaps;
        Some(inside || covers)
    }

    /// How many rows touch the viewport, from the first that does. `None`
    /// under the conditions of [`row_is_in_view`](Self::row_is_in_view).
    pub fn rows_in_view(&self) -> Option<usize> {
        let state = &self.state;
        let viewport = state.viewport_bounds();
        if viewport.size.height <= px(0.) {
            return None;
        }
        let first = state.logical_scroll_top().item_ix;
        let touching = (first..self.count)
            .map_while(|ix| state.bounds_for_item(ix))
            .take_while(|row| row.top() < viewport.bottom())
            .filter(|row| row.bottom() > viewport.top())
            .count();
        Some(touching)
    }

    /// Called after each layout: when the user scrolled back to the end,
    /// the hint about rows below goes. The list resumes following inside
    /// its own layout, so a scroll handler would see it one frame late.
    fn after_layout(&mut self, cx: &mut Context<Self>) {
        self.restore_estimates(cx);
        self.sync_tail(cx);
    }

    /// GPUI drops every height hint when a list is laid out for the first
    /// time and again whenever its width changes, because wrapped rows change
    /// height with the width. The scroll range would then shrink to the rows
    /// measured so far, so the estimate goes back in. Rows that are laid out
    /// at the moment keep their size as their hint and are measured again
    /// on the next frame.
    fn restore_estimates(&mut self, cx: &mut Context<Self>) {
        let width = self.state.viewport_bounds().size.width;
        if width == self.hinted_width {
            return;
        }
        self.hinted_width = width;
        self.state
            .clone()
            .with_uniform_item_height(self.estimated_row_height);
        cx.notify();
    }

    fn sync_tail(&mut self, cx: &mut Context<Self>) {
        if self.tail.pending() > 0 && self.is_following_tail() && self.tail.reached_tail() {
            cx.emit(VirtualListEvent::TailReached);
            cx.notify();
        }
    }
}

impl Render for VirtualList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The bar's strip stands beside the rows, which the padding keeps
        // out of it. The last layout decides, so the first frame has none.
        let strip = reserves_strip(cx, ScrollbarVisibility::FollowSystem, self.metrics());
        let render_row = self.render_row.clone();
        // A row's id sits under the list's own, so equal indexes of two
        // lists in one window stay apart.
        let (labelled, count) = (self.label.is_some(), self.count);
        let render_row: RenderRow = Rc::new(move |ix, window, cx| {
            let row = render_row(ix, window, cx);
            if !labelled {
                return row;
            }
            row_accessible(ix, count)
                .apply(div().id(("row", ix)))
                .child(row)
                .into_any_element()
        });
        let content = list(self.state.clone(), move |ix, window, cx| {
            render_row(ix, window, cx)
        })
        .size_full();
        let scrollbar = Scrollbar::new(child_id(&self.id, "scrollbar"), self.state.clone());
        let this = cx.weak_entity();
        let host = div().id(self.id.clone());
        let host = match &self.label {
            Some(label) => list_accessible(label).apply(host),
            None => host,
        };
        host.relative()
            .size_full()
            .when(strip, |host| host.pr(px(TRACK_WIDTH)))
            .child(content)
            // After the list's own prepaint, so its follow state is current.
            .child(
                canvas(
                    move |_, _, cx| {
                        crate::released::ignore_released(
                            this.update(cx, |list, cx| list.after_layout(cx)),
                        );
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_0(),
            )
            .child(scrollbar)
    }
}

#[cfg(test)]
#[path = "virtual_list_tests.rs"]
mod tests;
