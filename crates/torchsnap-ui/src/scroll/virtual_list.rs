// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `VirtualList` over GPUI's `list` and `uniform_list`.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, ElementId, EventEmitter, FollowMode, InteractiveElement, IntoElement,
    ListAlignment, ListState, ParentElement, Pixels, Render, ScrollStrategy, SharedString, Styled,
    UniformListScrollHandle, Window, canvas, div, list, px, uniform_list,
};

use super::child_id;
use super::scrollbar::{Metrics, Scrollbar};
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

/// How the rows' heights are known.
enum Rows {
    /// Rows of any height, measured lazily as they come near the viewport.
    Variable(ListState),
    /// Rows of one height, taken from the first row.
    Uniform(UniformListScrollHandle),
}

/// A scrolling list of many rows that renders only the ones near the
/// viewport, with a scrollbar and optional tail following for logs. The
/// caller keeps it as an entity, feeds it row counts and renders rows
/// through the callback. It does not hold the rows themselves.
pub struct VirtualList {
    id: ElementId,
    rows: Rows,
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
        let mut list = Self::new(id, Rows::Variable(state), count, render_row);
        list.estimated_row_height = estimated_row_height;
        list
    }

    /// Rows of one height, which makes the scroll range exact from the
    /// first frame.
    pub fn uniform(
        id: impl Into<ElementId>,
        count: usize,
        render_row: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self::new(
            id,
            Rows::Uniform(UniformListScrollHandle::new()),
            count,
            render_row,
        )
    }

    fn new(
        id: impl Into<ElementId>,
        rows: Rows,
        count: usize,
        render_row: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            rows,
            count,
            label: None,
            render_row: Rc::new(render_row),
            estimated_row_height: px(0.),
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
        match &self.rows {
            Rows::Variable(state) => state.set_follow_mode(FollowMode::Tail),
            Rows::Uniform(handle) => handle.scroll_to_bottom(),
        }
        self
    }

    /// Content height, viewport height and offset as the scrollbar sees them.
    pub fn metrics(&self) -> Metrics {
        match &self.rows {
            Rows::Variable(state) => state.metrics(),
            Rows::Uniform(handle) => handle.metrics(),
        }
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
        match &self.rows {
            Rows::Variable(state) => state.is_following_tail(),
            Rows::Uniform(handle) => handle.is_scrolled_to_end().unwrap_or(true),
        }
    }

    /// `count` rows were added at the end.
    pub fn rows_appended(&mut self, count: usize, cx: &mut Context<Self>) {
        // Whether the view sits at the tail has to be read before the new
        // rows change what the tail is.
        let following = self.is_following_tail();
        let old = self.count;
        self.count += count;
        match &self.rows {
            Rows::Variable(state) => {
                state.splice(old..old, count);
            }
            // Only the variable list follows by itself.
            Rows::Uniform(handle) if self.follow_tail && following => handle.scroll_to_bottom(),
            Rows::Uniform(_) => {}
        }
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
        if let Rows::Variable(state) = &self.rows {
            state.splice(0..count, 0);
        }
        cx.notify();
    }

    /// Every row changed, for a new filter or a cleared buffer. Cached
    /// heights are dropped and, when following, the view goes to the tail.
    pub fn reset(&mut self, count: usize, cx: &mut Context<Self>) {
        self.count = count;
        match &self.rows {
            Rows::Variable(state) => {
                state.reset_with_uniform_height(count, self.estimated_row_height);
                if self.follow_tail {
                    state.set_follow_mode(FollowMode::Tail);
                }
            }
            Rows::Uniform(handle) if self.follow_tail => handle.scroll_to_bottom(),
            Rows::Uniform(handle) => handle.scroll_to_item(0, ScrollStrategy::Top),
        }
        if self.tail.reached_tail() {
            cx.emit(VirtualListEvent::TailReached);
        }
        cx.notify();
    }

    /// Scrolls to the newest row and resumes following.
    pub fn jump_to_tail(&mut self, cx: &mut Context<Self>) {
        match &self.rows {
            Rows::Variable(state) if self.follow_tail => state.set_follow_mode(FollowMode::Tail),
            Rows::Variable(state) => state.scroll_to_end(),
            Rows::Uniform(handle) => handle.scroll_to_bottom(),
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
        match &self.rows {
            Rows::Variable(state) => {
                // A following list snaps back to its end on each layout.
                // Pausing keeps the revealed row in place, and the list
                // resumes by itself if the row is at the end.
                state.pause_following_tail();
                state.scroll_to_reveal_item(ix);
            }
            Rows::Uniform(handle) => handle.scroll_to_item(ix, ScrollStrategy::Nearest),
        }
        cx.notify();
    }

    /// Scrolls by `distance` pixels, down when positive, kept within the
    /// content, for a view that scrolls the list from the keyboard.
    pub fn scroll_by(&mut self, distance: f32, cx: &mut Context<Self>) {
        let metrics = self.metrics();
        let target = (metrics.offset + distance).clamp(0.0, metrics.max_offset());
        match &self.rows {
            Rows::Variable(state) => state.set_offset(target),
            Rows::Uniform(handle) => handle.set_offset(target),
        }
        cx.notify();
    }

    /// Every row may have changed height, for a change of the rows' own
    /// layout such as a column that got wider. Heights are measured again
    /// as rows are laid out, and the scroll position stays.
    pub fn rows_changed(&mut self, cx: &mut Context<Self>) {
        if let Rows::Variable(state) = &self.rows {
            state.remeasure();
        }
        cx.notify();
    }

    /// Whether row `ix` is in view, so a keyboard selection can tell that it
    /// has to scroll the row back first. A row is in view when it lies
    /// inside the viewport, or, being taller than the viewport, covers part
    /// of it: such a row can never lie inside. A row that was not measured
    /// at or after the scroll top counts as outside, since the list measures
    /// every row it lays out in the viewport. `None` while the list has not
    /// been laid out, and for a uniform list.
    pub fn row_is_in_view(&self, ix: usize) -> Option<bool> {
        let Rows::Variable(state) = &self.rows else {
            return None;
        };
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
        let Rows::Variable(state) = &self.rows else {
            return None;
        };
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
        let Rows::Variable(state) = &self.rows else {
            return;
        };
        let width = state.viewport_bounds().size.width;
        if width == self.hinted_width {
            return;
        }
        self.hinted_width = width;
        state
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
        let content = match &self.rows {
            Rows::Variable(state) => list(state.clone(), move |ix, window, cx| {
                render_row(ix, window, cx)
            })
            .size_full()
            .into_any_element(),
            Rows::Uniform(handle) => {
                uniform_list(self.id.clone(), self.count, move |range, window, cx| {
                    range
                        .map(|ix| render_row(ix, window, cx))
                        .collect::<Vec<_>>()
                })
                .track_scroll(handle)
                .size_full()
                .into_any_element()
            }
        };
        let scrollbar = match &self.rows {
            Rows::Variable(state) => Scrollbar::new(child_id(&self.id, "scrollbar"), state.clone()),
            Rows::Uniform(handle) => {
                Scrollbar::new(child_id(&self.id, "scrollbar"), handle.clone())
            }
        };
        let this = cx.weak_entity();
        let host = div().id(self.id.clone());
        let host = match &self.label {
            Some(label) => list_accessible(label).apply(host),
            None => host,
        };
        host.relative()
            .size_full()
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
mod tests {
    use std::cell::RefCell;

    use gpui::{
        AppContext, Entity, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px,
    };

    use super::*;

    // ---- the tracker, without a window ----

    #[test]
    fn rows_arriving_off_the_tail_add_up() {
        // (following, count, expected return, pending afterwards)
        let steps = [
            (true, 5, None, 0),
            (false, 5, Some(5), 5),
            (false, 3, Some(8), 8),
            (false, 0, None, 8),
            (true, 2, None, 8),
        ];
        let mut tracker = TailTracker::default();
        for (following, count, expected, pending) in steps {
            assert_eq!(tracker.rows_appended(count, following), expected);
            assert_eq!(tracker.pending(), pending);
        }
    }

    #[test]
    fn reaching_the_tail_reports_only_when_something_was_pending() {
        let mut tracker = TailTracker::default();
        assert!(!tracker.reached_tail());
        tracker.rows_appended(4, false);
        assert!(tracker.reached_tail());
        assert_eq!(tracker.pending(), 0);
        assert!(!tracker.reached_tail());
    }

    #[test]
    fn clearing_forgets_pending_rows() {
        let mut tracker = TailTracker::default();
        tracker.rows_appended(4, false);
        tracker.clear();
        assert_eq!(tracker, TailTracker::default());
    }

    // ---- the list in a window ----

    const WIDTH: f32 = 200.0;
    const VIEWPORT: f32 = 100.0;

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Variable,
        Uniform,
        /// Variable rows that are each taller than the viewport.
        Tall,
    }

    const MODES: [Mode; 2] = [Mode::Variable, Mode::Uniform];

    /// Row heights: 20 px, or 20 to 40 px in the variable list.
    fn row_height(mode: Mode, ix: usize) -> f32 {
        match mode {
            Mode::Uniform => 20.0,
            Mode::Variable => 20.0 + (ix % 3) as f32 * 10.0,
            Mode::Tall => 150.0,
        }
    }

    struct Root {
        list: Entity<VirtualList>,
    }

    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(WIDTH)).h(px(VIEWPORT)).child(self.list.clone())
        }
    }

    type Events = Rc<RefCell<Vec<VirtualListEvent>>>;

    fn mount(
        cx: &mut TestAppContext,
        mode: Mode,
        count: usize,
        follow: bool,
    ) -> (Entity<VirtualList>, Events, &mut VisualTestContext) {
        let render_row = move |ix: usize, _: &mut Window, _: &mut App| {
            div()
                .h(px(row_height(mode, ix)))
                .child(format!("row {ix}"))
                .into_any_element()
        };
        let list = cx.new(|_| {
            let list = match mode {
                Mode::Variable | Mode::Tall => {
                    VirtualList::variable("log", count, px(30.), render_row)
                }
                Mode::Uniform => VirtualList::uniform("log", count, render_row),
            };
            if follow { list.follow_tail() } else { list }
        });
        let events = Events::default();
        let sink = events.clone();
        let shared = list.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Root { list: shared });
        cx.update(|_, cx| {
            cx.subscribe(&list, move |_, event: &VirtualListEvent, _| {
                sink.borrow_mut().push(*event);
            })
            .detach();
        });
        settle(cx);
        (list, events, cx)
    }

    /// Runs the frames a change needs: the render, the scrollbar's
    /// follow-up frame and the list's own re-anchoring.
    fn settle(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        cx.run_until_parked();
    }

    fn metrics(list: &Entity<VirtualList>, cx: &mut VisualTestContext) -> Metrics {
        cx.read_entity(list, |list, _| list.metrics())
    }

    fn at_end(list: &Entity<VirtualList>, cx: &mut VisualTestContext) -> bool {
        let m = metrics(list, cx);
        m.is_scrollable() && m.offset >= m.max_offset() - 0.5
    }

    fn wheel(cx: &mut VisualTestContext, dy: f32) {
        cx.simulate_event(ScrollEvent {
            position: point(px(50.), px(50.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
            ..Default::default()
        });
        settle(cx);
    }

    fn append(list: &Entity<VirtualList>, count: usize, cx: &mut VisualTestContext) {
        list.update(cx, |list, cx| list.rows_appended(count, cx));
        settle(cx);
    }

    #[gpui::test]
    fn a_following_list_stays_at_the_end_as_rows_arrive(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, events, cx) = mount(cx, mode, 50, true);
            assert!(
                at_end(&list, cx),
                "{mode:?} starts at the end",
                mode = mode as u8
            );
            append(&list, 10, cx);
            assert!(at_end(&list, cx), "after 10 more rows");
            assert!(events.borrow().is_empty());
            assert_eq!(list.read_with(cx, |l, _| l.row_count()), 60);
        }
    }

    #[gpui::test]
    fn rows_arriving_while_scrolled_up_are_counted_and_the_view_stays(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, events, cx) = mount(cx, mode, 50, true);
            wheel(cx, 60.0);
            assert!(!list.read_with(cx, |l, _| l.is_following_tail()));
            let before = metrics(&list, cx).offset;

            append(&list, 5, cx);
            append(&list, 3, cx);

            assert_eq!(
                *events.borrow(),
                [
                    VirtualListEvent::RowsBelow { pending: 5 },
                    VirtualListEvent::RowsBelow { pending: 8 },
                ]
            );
            assert_eq!(list.read_with(cx, |l, _| l.pending_rows()), 8);
            assert_eq!(metrics(&list, cx).offset, before, "the view did not move");
        }
    }

    #[gpui::test]
    fn scrolling_back_to_the_end_reports_the_tail(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, events, cx) = mount(cx, mode, 50, true);
            wheel(cx, 60.0);
            append(&list, 5, cx);
            wheel(cx, -100_000.0);
            assert!(at_end(&list, cx));
            assert_eq!(events.borrow().last(), Some(&VirtualListEvent::TailReached));
            assert_eq!(list.read_with(cx, |l, _| l.pending_rows()), 0);
            assert!(list.read_with(cx, |l, _| l.is_following_tail()));
            // Following again: the next rows move the view.
            append(&list, 5, cx);
            assert!(at_end(&list, cx));
        }
    }

    #[gpui::test]
    fn jumping_to_the_tail_clears_the_pending_rows(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, events, cx) = mount(cx, mode, 50, true);
            wheel(cx, 60.0);
            append(&list, 5, cx);
            list.update(cx, |l, cx| l.jump_to_tail(cx));
            settle(cx);
            assert!(at_end(&list, cx));
            assert_eq!(list.read_with(cx, |l, _| l.pending_rows()), 0);
            assert_eq!(events.borrow().last(), Some(&VirtualListEvent::TailReached));
        }
    }

    #[gpui::test]
    fn a_list_that_does_not_follow_reports_nothing(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, events, cx) = mount(cx, mode, 50, false);
            wheel(cx, 60.0);
            append(&list, 5, cx);
            assert!(events.borrow().is_empty());
            assert_eq!(list.read_with(cx, |l, _| l.pending_rows()), 0);
        }
    }

    #[gpui::test]
    fn a_reset_goes_to_the_tail_and_forgets_pending_rows(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, _, cx) = mount(cx, mode, 50, true);
            wheel(cx, 60.0);
            append(&list, 5, cx);
            list.update(cx, |l, cx| l.reset(30, cx));
            settle(cx);
            assert_eq!(list.read_with(cx, |l, _| l.row_count()), 30);
            assert_eq!(list.read_with(cx, |l, _| l.pending_rows()), 0);
            assert!(at_end(&list, cx));
        }
    }

    #[gpui::test]
    fn removing_rows_from_the_start_shrinks_the_list(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, _, cx) = mount(cx, mode, 50, true);
            list.update(cx, |l, cx| l.rows_removed_from_start(20, cx));
            settle(cx);
            assert_eq!(list.read_with(cx, |l, _| l.row_count()), 30);
            assert!(at_end(&list, cx));
            list.update(cx, |l, cx| l.rows_removed_from_start(500, cx));
            assert_eq!(list.read_with(cx, |l, _| l.row_count()), 0);
        }
    }

    // ---- what a reader is told ----

    #[test]
    fn the_list_is_a_named_list_and_a_row_knows_its_place() {
        assert_eq!(
            list_accessible(&"Log records".into()),
            Accessible::labelled(Role::List, "Log records")
        );
        let row = row_accessible(2, 120);
        assert_eq!(row.role, Role::ListItem);
        assert_eq!(row.in_set, Some((3, 120)), "counted from 1");
    }

    #[gpui::test]
    fn naming_the_list_changes_nothing_about_its_layout(cx: &mut TestAppContext) {
        for mode in MODES {
            let measure = |labelled: bool, cx: &mut TestAppContext| {
                let render_row = move |ix: usize, _: &mut Window, _: &mut App| {
                    div()
                        .h(px(row_height(mode, ix)))
                        .child(format!("row {ix}"))
                        .into_any_element()
                };
                let list = cx.new(|_| {
                    let list = match mode {
                        Mode::Variable | Mode::Tall => {
                            VirtualList::variable("log", 50, px(30.), render_row)
                        }
                        Mode::Uniform => VirtualList::uniform("log", 50, render_row),
                    };
                    if labelled {
                        list.aria_label("Log")
                    } else {
                        list
                    }
                });
                let shared = list.clone();
                let (_, cx) = cx.add_window_view(move |_, _| Root { list: shared });
                settle(cx);
                metrics(&list, cx)
            };
            let plain = measure(false, cx);
            let named = measure(true, cx);
            assert_eq!(named.content, plain.content);
            assert_eq!(named.viewport, plain.viewport);
        }
    }

    // ---- which rows are in view ----

    fn in_view(list: &Entity<VirtualList>, ix: usize, cx: &mut VisualTestContext) -> Option<bool> {
        list.read_with(cx, |list, _| list.row_is_in_view(ix))
    }

    #[gpui::test]
    fn a_row_inside_the_viewport_is_in_view_and_the_others_are_not(cx: &mut TestAppContext) {
        // Rows of 20, 30 and 40 px in a viewport of 100: rows 0 to 2 end at
        // 90, row 3 starts at 90 and ends at 110.
        let (list, _, cx) = mount(cx, Mode::Variable, 50, false);
        assert_eq!(in_view(&list, 0, cx), Some(true));
        assert_eq!(in_view(&list, 2, cx), Some(true));
        assert_eq!(in_view(&list, 3, cx), Some(false), "cut off at the bottom");
        assert_eq!(in_view(&list, 40, cx), Some(false), "never measured");
    }

    #[gpui::test]
    fn a_row_scrolled_above_the_viewport_is_not_in_view(cx: &mut TestAppContext) {
        let (list, _, cx) = mount(cx, Mode::Variable, 50, false);
        wheel(cx, -200.0);
        assert_eq!(in_view(&list, 0, cx), Some(false));
        assert_eq!(in_view(&list, 1, cx), Some(false));
    }

    #[gpui::test]
    fn a_row_taller_than_the_viewport_is_in_view_while_it_covers_the_viewport(
        cx: &mut TestAppContext,
    ) {
        let (list, _, cx) = mount(cx, Mode::Tall, 10, false);
        assert_eq!(in_view(&list, 0, cx), Some(true), "it fills the viewport");
        assert_eq!(in_view(&list, 1, cx), Some(false), "it starts below");
    }

    #[gpui::test]
    fn a_list_that_has_not_been_laid_out_does_not_know(cx: &mut TestAppContext) {
        let list = cx
            .new(|_| VirtualList::variable("log", 50, px(30.), |_, _, _| div().into_any_element()));
        assert_eq!(list.read_with(cx, |list, _| list.row_is_in_view(0)), None);
        assert_eq!(list.read_with(cx, |list, _| list.rows_in_view()), None);
    }

    #[gpui::test]
    fn a_uniform_list_does_not_know(cx: &mut TestAppContext) {
        let (list, _, cx) = mount(cx, Mode::Uniform, 50, false);
        assert_eq!(in_view(&list, 0, cx), None);
    }

    #[gpui::test]
    fn changing_every_row_keeps_the_rows_in_view_known(cx: &mut TestAppContext) {
        let (list, _, cx) = mount(cx, Mode::Variable, 50, false);
        list.update(cx, |list, cx| list.rows_changed(cx));
        assert_eq!(in_view(&list, 0, cx), Some(true), "before the next frame");
        assert_eq!(in_view(&list, 3, cx), Some(false));
        settle(cx);
        assert_eq!(in_view(&list, 0, cx), Some(true));
        assert_eq!(in_view(&list, 40, cx), Some(false));
    }

    #[gpui::test]
    fn a_reset_of_a_following_list_reveals_the_end_and_not_the_start(cx: &mut TestAppContext) {
        let (list, _, cx) = mount(cx, Mode::Variable, 50, true);
        list.update(cx, |list, cx| list.reset(30, cx));
        settle(cx);
        assert_eq!(in_view(&list, 0, cx), Some(false));
        assert_eq!(in_view(&list, 29, cx), Some(true));
    }

    #[gpui::test]
    fn the_rows_in_view_are_the_rows_that_touch_the_viewport(cx: &mut TestAppContext) {
        let (list, _, cx) = mount(cx, Mode::Variable, 50, false);
        let count = |cx: &mut VisualTestContext| list.read_with(cx, |list, _| list.rows_in_view());
        assert_eq!(count(cx), Some(4), "rows 0 to 2 and the cut-off row 3");
        wheel(cx, -45.0);
        assert!(count(cx).is_some_and(|n| n >= 3));

        let (tall, _, cx) = mount(cx, Mode::Tall, 10, false);
        assert_eq!(
            tall.read_with(cx, |list, _| list.rows_in_view()),
            Some(1),
            "one row fills the viewport"
        );
    }

    // ---- revealing a row ----

    /// The top of row `ix` from the top of the content.
    fn row_top(mode: Mode, ix: usize) -> f32 {
        (0..ix).map(|row| row_height(mode, row)).sum()
    }

    fn row_is_visible(
        mode: Mode,
        ix: usize,
        list: &Entity<VirtualList>,
        cx: &mut VisualTestContext,
    ) -> bool {
        let offset = metrics(list, cx).offset;
        let top = row_top(mode, ix);
        top >= offset - 0.5 && top + row_height(mode, ix) <= offset + VIEWPORT + 0.5
    }

    #[gpui::test]
    fn revealing_a_row_that_is_in_view_does_not_move_the_list(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, _, cx) = mount(cx, mode, 50, false);
            wheel(cx, 60.0);
            let before = metrics(&list, cx).offset;
            // The viewport holds rows from `before` to `before + 100`.
            let inside = (0..50)
                .find(|&ix| row_is_visible(mode, ix, &list, cx))
                .expect("some row is in view");
            list.update(cx, |l, cx| l.scroll_to_row(inside, cx));
            settle(cx);
            assert_eq!(metrics(&list, cx).offset, before, "row {inside}");
        }
    }

    #[gpui::test]
    fn revealing_a_row_outside_the_view_scrolls_it_in(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, _, cx) = mount(cx, mode, 50, false);
            list.update(cx, |l, cx| l.scroll_to_row(30, cx));
            settle(cx);
            assert!(row_is_visible(mode, 30, &list, cx), "scrolled down to 30");
            list.update(cx, |l, cx| l.scroll_to_row(2, cx));
            settle(cx);
            assert!(row_is_visible(mode, 2, &list, cx), "scrolled back up to 2");
        }
    }

    #[gpui::test]
    fn revealing_a_row_above_the_tail_stops_a_following_list_following(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, events, cx) = mount(cx, mode, 50, true);
            assert!(list.read_with(cx, |l, _| l.is_following_tail()));
            list.update(cx, |l, cx| l.scroll_to_row(5, cx));
            settle(cx);
            assert!(row_is_visible(mode, 5, &list, cx));
            assert!(!list.read_with(cx, |l, _| l.is_following_tail()));
            // New rows now arrive out of sight, and the view stays on row 5.
            let before = metrics(&list, cx).offset;
            append(&list, 4, cx);
            assert_eq!(
                *events.borrow(),
                [VirtualListEvent::RowsBelow { pending: 4 }]
            );
            assert_eq!(metrics(&list, cx).offset, before);
        }
    }

    #[gpui::test]
    fn revealing_the_last_row_keeps_a_following_list_following(cx: &mut TestAppContext) {
        for mode in MODES {
            let (list, _, cx) = mount(cx, mode, 50, true);
            list.update(cx, |l, cx| l.scroll_to_row(49, cx));
            settle(cx);
            assert!(list.read_with(cx, |l, _| l.is_following_tail()));
            append(&list, 3, cx);
            assert!(at_end(&list, cx));
        }
    }

    // ---- stress: what the probe left out ----
    //
    // 10,000 rows of wrapped text at varying heights, the shape of the
    // console's log. The tests pin the behaviour the console relies on and
    // bound how many rows a step builds, counted through the row callback.

    use std::cell::Cell;

    const ROWS: usize = 10_000;

    /// A window whose width the test can change, as a resized window would.
    struct Resizable {
        list: Entity<VirtualList>,
        width: f32,
    }

    impl Render for Resizable {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(self.width))
                .h(px(VIEWPORT))
                .child(self.list.clone())
        }
    }

    /// A log row: its text is 30 to 210 characters, so it wraps onto one to
    /// several lines depending on the width.
    fn log_row(ix: usize) -> AnyElement {
        div()
            .child("x".repeat(30 * (ix % 7 + 1)))
            .into_any_element()
    }

    struct Stress {
        list: Entity<VirtualList>,
        window: Entity<Resizable>,
        built: Rc<Cell<usize>>,
        events: Events,
    }

    fn mount_stress(cx: &mut TestAppContext, follow: bool) -> (Stress, &mut VisualTestContext) {
        let built = Rc::new(Cell::new(0));
        let counter = built.clone();
        let list = cx.new(|_| {
            let list = VirtualList::variable("log", ROWS, px(60.), move |ix, _, _| {
                counter.set(counter.get() + 1);
                log_row(ix)
            });
            if follow { list.follow_tail() } else { list }
        });
        let events = Events::default();
        let sink = events.clone();
        let shared = list.clone();
        let (window, cx) = cx.add_window_view(move |_, _| Resizable {
            list: shared,
            width: 200.0,
        });
        cx.update(|_, cx| {
            cx.subscribe(&list, move |_, event: &VirtualListEvent, _| {
                sink.borrow_mut().push(*event);
            })
            .detach();
        });
        settle(cx);
        (
            Stress {
                list,
                window,
                built,
                events,
            },
            cx,
        )
    }

    impl Stress {
        /// Rows `f` made the list build.
        fn measure(
            &self,
            cx: &mut VisualTestContext,
            f: impl FnOnce(&mut VisualTestContext),
        ) -> usize {
            let before = self.built.get();
            f(cx);
            self.built.get() - before
        }

        fn top_row(&self, cx: &mut VisualTestContext) -> usize {
            self.list.read_with(cx, |list, _| match &list.rows {
                Rows::Variable(state) => state.logical_scroll_top().item_ix,
                Rows::Uniform(_) => unreachable!("the stress list has variable rows"),
            })
        }

        fn set_width(&self, width: f32, cx: &mut VisualTestContext) {
            self.window.update(cx, |root, cx| {
                root.width = width;
                cx.notify();
            });
            settle(cx);
        }
    }

    #[gpui::test]
    fn stress_the_first_layout_builds_only_rows_near_the_viewport(cx: &mut TestAppContext) {
        let (stress, cx) = mount_stress(cx, true);
        // GPUI drops the height estimate on the first layout; the list puts it
        // back, so the scroll range covers all rows and not the few measured.
        assert!(metrics(&stress.list, cx).content > 500_000.0);
        assert!(
            stress.built.get() < 200,
            "lazy measuring built {} rows",
            stress.built.get()
        );
    }

    #[gpui::test]
    fn stress_scrolling_away_from_the_tail_and_back(cx: &mut TestAppContext) {
        let (stress, cx) = mount_stress(cx, true);
        assert!(at_end(&stress.list, cx));
        let total = metrics(&stress.list, cx);

        // Away: a long upward scroll, one wheel notch at a time.
        let built = stress.measure(cx, |cx| {
            for _ in 0..200 {
                wheel(cx, 50.0);
            }
        });
        let scrolled = metrics(&stress.list, cx);
        assert!(!stress.list.read_with(cx, |l, _| l.is_following_tail()));
        // The offset counts unmeasured rows at the estimate, and the rows are
        // taller than that, so 10,000 px of wheel moves the offset less.
        assert!(scrolled.offset < total.offset - 3_000.0);
        assert!(built < 200 * 60, "{built} rows built while scrolling");

        // Rows keep arriving: the view stays and they are counted.
        let before = scrolled.offset;
        for _ in 0..4 {
            append(&stress.list, 25, cx);
        }
        assert_eq!(metrics(&stress.list, cx).offset, before);
        assert_eq!(
            stress.events.borrow().last(),
            Some(&VirtualListEvent::RowsBelow { pending: 100 })
        );

        // Back: the scrollbar jumps to the end, which resumes following.
        stress.list.update(cx, |l, cx| {
            if let Rows::Variable(state) = &l.rows {
                let m = state.metrics();
                state.set_offset(m.max_offset());
            }
            cx.notify();
        });
        settle(cx);
        assert!(at_end(&stress.list, cx), "back at the end");
        assert!(stress.list.read_with(cx, |l, _| l.is_following_tail()));
        assert_eq!(
            stress.events.borrow().last(),
            Some(&VirtualListEvent::TailReached)
        );

        // And the next rows follow again.
        append(&stress.list, 25, cx);
        assert!(at_end(&stress.list, cx));
    }

    #[gpui::test]
    fn stress_a_width_change_keeps_the_position(cx: &mut TestAppContext) {
        // At the tail.
        let (stress, cx) = mount_stress(cx, true);
        let built = stress.measure(cx, |cx| stress.set_width(260.0, cx));
        assert!(at_end(&stress.list, cx));
        assert!(stress.list.read_with(cx, |l, _| l.is_following_tail()));
        assert!(built < 200, "{built} rows re-measured");
        assert!(
            metrics(&stress.list, cx).content > 500_000.0,
            "the estimate survives the width change"
        );

        // In the middle: the row at the top stays the row at the top.
        stress.list.update(cx, |l, _| {
            if let Rows::Variable(state) = &l.rows {
                state.set_offset(state.metrics().content / 2.0);
            }
        });
        settle(cx);
        let top = stress.top_row(cx);
        let built = stress.measure(cx, |cx| stress.set_width(180.0, cx));
        assert_eq!(stress.top_row(cx), top);
        assert!(built < 200, "{built} rows re-measured");
    }

    #[gpui::test]
    fn stress_filtering_with_reset(cx: &mut TestAppContext) {
        let (stress, cx) = mount_stress(cx, true);
        wheel(cx, 5_000.0);
        assert!(!stress.list.read_with(cx, |l, _| l.is_following_tail()));

        // A filter that keeps 300 rows.
        let built = stress.measure(cx, |cx| {
            stress.list.update(cx, |l, cx| l.reset(300, cx));
            settle(cx);
        });
        assert_eq!(stress.list.read_with(cx, |l, _| l.row_count()), 300);
        assert!(at_end(&stress.list, cx), "a reset goes to the tail");
        assert!(built < 200);

        // Clearing the filter brings all rows back, still at the tail.
        let built = stress.measure(cx, |cx| {
            stress.list.update(cx, |l, cx| l.reset(ROWS, cx));
            settle(cx);
        });
        assert!(at_end(&stress.list, cx));
        assert!(built < 200);

        // Rows appended after a reset still follow.
        append(&stress.list, 10, cx);
        assert!(at_end(&stress.list, cx));
    }

    #[gpui::test]
    fn stress_a_reset_of_a_list_that_does_not_follow_goes_to_the_top(cx: &mut TestAppContext) {
        let (stress, cx) = mount_stress(cx, false);
        stress.list.update(cx, |l, _| {
            if let Rows::Variable(state) = &l.rows {
                state.set_offset(state.metrics().content / 2.0);
            }
        });
        settle(cx);
        assert!(stress.top_row(cx) > 1_000);
        stress.list.update(cx, |l, cx| l.reset(300, cx));
        settle(cx);
        assert_eq!(stress.top_row(cx), 0);
    }
}
