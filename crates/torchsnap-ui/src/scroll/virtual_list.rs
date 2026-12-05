// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `VirtualList` over GPUI's `list` and `uniform_list`.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, ElementId, EventEmitter, FollowMode, InteractiveElement, IntoElement,
    ListAlignment, ListState, ParentElement, Render, ScrollStrategy, Styled,
    UniformListScrollHandle, Window, canvas, div, list, px, uniform_list,
};

use super::child_id;
use super::scrollbar::{Metrics, Scrollbar};
use super::source::ScrollSource;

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
    render_row: RenderRow,
    follow_tail: bool,
    tail: TailTracker,
}

impl EventEmitter<VirtualListEvent> for VirtualList {}

impl VirtualList {
    /// Rows of varying height.
    pub fn variable(
        id: impl Into<ElementId>,
        count: usize,
        render_row: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        // Rows within 200 px of the viewport are laid out ahead of time so
        // scrolling does not pop them in.
        let state = ListState::new(count, ListAlignment::Top, px(200.));
        Self::new(id, Rows::Variable(state), count, render_row)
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
            render_row: Rc::new(render_row),
            follow_tail: false,
            tail: TailTracker::default(),
        }
    }

    /// Keeps the newest row in view while the user has not scrolled up.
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
            Rows::Variable(state) => state.splice(old..old, count),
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
                state.reset(count);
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

    /// Called after each layout: when the user scrolled back to the end,
    /// the hint about rows below goes. The list resumes following inside
    /// its own layout, so a scroll handler would see it one frame late.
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
        div()
            .id(self.id.clone())
            .relative()
            .size_full()
            .child(content)
            // After the list's own prepaint, so its follow state is current.
            .child(
                canvas(
                    move |_, _, cx| {
                        this.update(cx, |list, cx| list.sync_tail(cx)).ok();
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
    }

    const MODES: [Mode; 2] = [Mode::Variable, Mode::Uniform];

    /// Row heights: 20 px, or 20 to 40 px in the variable list.
    fn row_height(mode: Mode, ix: usize) -> f32 {
        match mode {
            Mode::Uniform => 20.0,
            Mode::Variable => 20.0 + (ix % 3) as f32 * 10.0,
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
                Mode::Variable => VirtualList::variable("log", count, render_row),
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
}
