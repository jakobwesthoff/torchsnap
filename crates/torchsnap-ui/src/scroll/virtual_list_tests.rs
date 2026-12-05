// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
            Mode::Variable | Mode::Tall => VirtualList::variable("log", count, px(30.), render_row),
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
fn a_row_taller_than_the_viewport_is_in_view_while_it_covers_the_viewport(cx: &mut TestAppContext) {
    let (list, _, cx) = mount(cx, Mode::Tall, 10, false);
    assert_eq!(in_view(&list, 0, cx), Some(true), "it fills the viewport");
    assert_eq!(in_view(&list, 1, cx), Some(false), "it starts below");
}

#[gpui::test]
fn a_list_that_has_not_been_laid_out_does_not_know(cx: &mut TestAppContext) {
    let list =
        cx.new(|_| VirtualList::variable("log", 50, px(30.), |_, _, _| div().into_any_element()));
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
    fn measure(&self, cx: &mut VisualTestContext, f: impl FnOnce(&mut VisualTestContext)) -> usize {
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
            state.set_offset(m.max_offset(), cx);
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
    stress.list.update(cx, |l, cx| {
        if let Rows::Variable(state) = &l.rows {
            state.set_offset(state.metrics().content / 2.0, cx);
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
    stress.list.update(cx, |l, cx| {
        if let Rows::Variable(state) = &l.rows {
            state.set_offset(state.metrics().content / 2.0, cx);
        }
    });
    settle(cx);
    assert!(stress.top_row(cx) > 1_000);
    stress.list.update(cx, |l, cx| l.reset(300, cx));
    settle(cx);
    assert_eq!(stress.top_row(cx), 0);
}

// ---- counting the rows a list builds ----

/// The rows built while the list settles after a wheel turn, in `mode`.
fn rows_built_by_a_wheel_turn(mode: Mode, cx: &mut TestAppContext) -> usize {
    let (list, _events, cx) = mount(cx, mode, 10_000, false);
    let built = list.update(cx, |list, _| list.count_built_rows());
    assert_eq!(built.get(), 0, "nothing was built since the count began");

    wheel(cx, -40.0);
    settle(cx);

    built.get()
}

#[gpui::test]
fn the_count_sees_the_rows_a_list_builds_near_its_viewport(cx: &mut TestAppContext) {
    let variable = rows_built_by_a_wheel_turn(Mode::Variable, cx);
    assert!(variable > 0, "the wheel turn built no row");
    assert!(variable < 100, "{variable} rows for a 100 px viewport");

    let uniform = rows_built_by_a_wheel_turn(Mode::Uniform, cx);
    assert!(uniform > 0, "the wheel turn built no row");
    assert!(uniform < 100, "{uniform} rows for a 100 px viewport");
}

// ---- the strip of an always shown bar ----

/// The width of the first row of a list of `count` rows in the 200 point
/// window, on a system that hides idle scrollbars or not.
fn row_width(cx: &mut TestAppContext, mode: Mode, count: usize, hides: bool) -> f32 {
    let _system = crate::test_support::scrollbars::SystemScrollbars::hiding(hides);
    let render_row = move |ix: usize, _: &mut Window, _: &mut App| {
        div()
            .w_full()
            .h(px(row_height(mode, ix)))
            .debug_selector(move || format!("row-{ix}"))
            .into_any_element()
    };
    let list = cx.new(|_| match mode {
        Mode::Uniform => VirtualList::uniform("log", count, render_row),
        _ => VirtualList::variable("log", count, px(30.), render_row),
    });
    let (_, cx) = cx.add_window_view(move |_, _| Root { list });
    settle(cx);
    f32::from(cx.debug_bounds("row-0").expect("the first row").size.width)
}

#[gpui::test]
fn a_list_that_scrolls_leaves_its_rows_a_strip_beside_an_always_shown_bar(cx: &mut TestAppContext) {
    for mode in MODES {
        assert_eq!(
            row_width(cx, mode, 50, false),
            WIDTH - crate::scroll::scrollbar::TRACK_WIDTH
        );
    }
}

#[gpui::test]
fn a_list_on_a_hiding_system_gives_its_rows_the_whole_width(cx: &mut TestAppContext) {
    for mode in MODES {
        assert_eq!(row_width(cx, mode, 50, true), WIDTH);
    }
}

#[gpui::test]
fn a_list_that_fits_reserves_no_strip(cx: &mut TestAppContext) {
    for mode in MODES {
        assert_eq!(row_width(cx, mode, 2, false), WIDTH);
    }
}
