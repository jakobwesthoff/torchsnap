// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Entity, TestAppContext, VisualTestContext, WindowAppearance, px};

use super::*;

const SLICE: Duration = Duration::from_millis(1);

/// Draws a [`Loading`] until `arrived`, counting its own renders.
struct Host {
    arrived: bool,
    ghost: bool,
    elapsed: Duration,
    after: Duration,
    renders: Rc<Cell<usize>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        let wait = if self.ghost {
            Loading::ghost("wait")
        } else {
            Loading::block("wait")
        };
        theme::window_root(cx).child(
            div()
                .debug_selector(|| "parent".into())
                .w(px(360.))
                .h(px(220.))
                .when_some((!self.arrived).then_some(wait), |parent, wait| {
                    parent.child(wait.after(self.after).elapsed(self.elapsed))
                }),
        )
    }
}

use gpui::prelude::FluentBuilder as _;

fn open(
    cx: &mut TestAppContext,
    ghost: bool,
    elapsed: Duration,
) -> (Entity<Host>, Rc<Cell<usize>>, &mut VisualTestContext) {
    open_after(cx, ghost, elapsed, LOADING_AFTER)
}

fn open_after(
    cx: &mut TestAppContext,
    ghost: bool,
    elapsed: Duration,
    after: Duration,
) -> (Entity<Host>, Rc<Cell<usize>>, &mut VisualTestContext) {
    cx.update(|cx| theme::Theme::force(WindowAppearance::Light, cx));
    let renders = Rc::new(Cell::new(0));
    let counter = renders.clone();
    let (host, cx) = cx.add_window_view(move |_, _| Host {
        arrived: false,
        ghost,
        elapsed,
        after,
        renders: counter,
    });
    draw(cx);
    (host, renders, cx)
}

/// Lets the timers that are due run, then draws the window.
fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

fn pass(cx: &mut VisualTestContext, by: Duration) {
    cx.executor().advance_clock(by);
    draw(cx);
}

fn arrive(host: &Entity<Host>, arrived: bool, cx: &mut VisualTestContext) {
    host.update(cx, |host, cx| {
        host.arrived = arrived;
        cx.notify();
    });
    draw(cx);
}

/// How many quads of the last frame have the skeleton's tint.
fn tinted(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| {
        let tint = theme::palette(cx).text_muted.opacity(SKELETON_OPACITY);
        window
            .painted_quads()
            .iter()
            .filter(|quad| quad.background.as_solid() == Some(tint))
            .count()
    })
}

/// The left edges of the shimmer's quads in the last frame.
fn band_edges(cx: &mut VisualTestContext) -> Vec<f32> {
    cx.update(|window, _| {
        window
            .painted_quads()
            .iter()
            .filter(|quad| quad.background.as_solid().is_none())
            .map(|quad| quad.bounds.origin.x.0)
            .collect()
    })
}

#[gpui::test]
fn nothing_is_drawn_before_the_debounce(cx: &mut TestAppContext) {
    for ghost in [false, true] {
        let (_, _, cx) = open(cx, ghost, Duration::ZERO);
        assert_eq!(tinted(cx), 0, "drawn at once");
        pass(cx, LOADING_AFTER - SLICE);
        assert_eq!(tinted(cx), 0, "drawn 1 ms before the debounce ended");
    }
}

#[gpui::test]
fn the_state_is_drawn_once_the_debounce_has_passed(cx: &mut TestAppContext) {
    for ghost in [false, true] {
        let (_, _, cx) = open(cx, ghost, Duration::ZERO);
        pass(cx, LOADING_AFTER);
        assert!(tinted(cx) > 0, "nothing drawn after the debounce");
        pass(cx, LOADING_AFTER * 4);
        assert!(tinted(cx) > 0, "the state went away again");
    }
}

/// Keeps a weak handle on every [`Wait`] that is created, so a test can ask
/// whether one is still alive without owning it.
fn watch_waits(cx: &mut TestAppContext) -> Rc<std::cell::RefCell<Vec<gpui::WeakEntity<Wait>>>> {
    let waits = Rc::new(std::cell::RefCell::new(Vec::new()));
    let recorded = waits.clone();
    cx.update(|cx| {
        cx.observe_new(move |_: &mut Wait, _, cx| {
            recorded.borrow_mut().push(cx.weak_entity());
        })
        .detach();
    });
    waits
}

#[gpui::test]
fn content_that_arrives_in_time_never_shows_the_state(cx: &mut TestAppContext) {
    let waits = watch_waits(cx);
    let (host, renders, cx) = open(cx, false, Duration::ZERO);
    assert_eq!(waits.borrow().len(), 1, "one wait was created");
    assert!(waits.borrow()[0].upgrade().is_some(), "the wait is alive");
    pass(cx, LOADING_AFTER - Duration::from_millis(50));
    arrive(&host, true, cx);
    assert!(
        waits.borrow()[0].upgrade().is_none(),
        "the finished wait, and with it its timer, is still alive"
    );
    // The clock passes without a draw of the test's own: a timer that
    // fires would dirty the window and the platform would draw it.
    let drawn = renders.get();
    cx.executor().advance_clock(LOADING_AFTER * 4);
    cx.run_until_parked();
    assert_eq!(
        renders.get(),
        drawn,
        "the timer of a finished wait still redrew the window"
    );
    draw(cx);
    assert_eq!(tinted(cx), 0, "the state showed after the content came");
}

#[gpui::test]
fn a_new_wait_counts_from_its_own_start(cx: &mut TestAppContext) {
    let (host, _, cx) = open(cx, false, Duration::ZERO);
    pass(cx, LOADING_AFTER);
    assert!(tinted(cx) > 0);
    arrive(&host, true, cx);
    assert_eq!(tinted(cx), 0);
    pass(cx, LOADING_AFTER * 4);

    arrive(&host, false, cx);
    assert_eq!(tinted(cx), 0, "the new wait inherited the old one's age");
    pass(cx, LOADING_AFTER - SLICE);
    assert_eq!(tinted(cx), 0);
    pass(cx, SLICE);
    assert!(tinted(cx) > 0);
}

#[gpui::test]
fn a_custom_debounce_replaces_the_default_one(cx: &mut TestAppContext) {
    let longer = LOADING_AFTER * 4;
    let (_, _, cx) = open_after(cx, false, Duration::ZERO, longer);
    pass(cx, LOADING_AFTER);
    assert_eq!(tinted(cx), 0, "the default debounce applied");
    pass(cx, longer - LOADING_AFTER - SLICE);
    assert_eq!(tinted(cx), 0, "drawn 1 ms before the custom debounce ended");
    pass(cx, SLICE);
    assert!(tinted(cx) > 0, "nothing drawn after the custom debounce");

    let shorter = LOADING_AFTER / 3;
    let (_, _, cx) = open_after(cx, false, Duration::ZERO, shorter);
    pass(cx, shorter);
    assert!(tinted(cx) > 0, "the default debounce applied");
}

#[gpui::test]
fn an_elapsed_offset_shows_the_state_at_once(cx: &mut TestAppContext) {
    let (_, _, cx) = open(cx, false, LOADING_AFTER);
    assert!(tinted(cx) > 0);
    let (_, _, cx) = open(cx, false, LOADING_AFTER - SLICE);
    assert_eq!(tinted(cx), 0);
}

#[gpui::test]
fn the_shimmer_moves_with_the_clock_and_asks_for_frames(cx: &mut TestAppContext) {
    let (_, _, cx) = open(cx, false, Duration::ZERO);
    pass(cx, LOADING_AFTER);
    let first = band_edges(cx);
    assert!(!first.is_empty(), "no shimmer drawn");
    assert!(
        cx.update(|window, cx| window.simulate_next_frame(cx)) > 0,
        "the shimmer asked for no frame"
    );
    pass(cx, Duration::from_millis(300));
    assert_ne!(band_edges(cx), first, "the band stood still");
}

#[gpui::test]
fn under_reduced_motion_the_state_is_still_and_asks_for_no_frames(cx: &mut TestAppContext) {
    let (_, _, cx) = open(cx, false, Duration::ZERO);
    cx.update(|_, cx| theme::Theme::set_reduce_motion(true, cx));
    pass(cx, LOADING_AFTER);
    assert!(tinted(cx) > 0, "the state must still show");
    assert!(band_edges(cx).is_empty(), "a band is drawn");
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(
        cx.update(|window, cx| window.simulate_next_frame(cx)),
        0,
        "a still state asked for frames"
    );
}

/// A quad of the last frame in points: where it is laid out, the part
/// of it the clip leaves visible, and whether it is a shimmer's (a
/// gradient) or a shape's (a solid tint).
struct Quad {
    bounds: gpui::Bounds<gpui::Pixels>,
    visible: gpui::Bounds<gpui::Pixels>,
    gradient: bool,
}

fn quads(cx: &mut VisualTestContext) -> Vec<Quad> {
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let points = |b: gpui::Bounds<gpui::ScaledPixels>| {
            gpui::Bounds::new(
                gpui::point(px(b.origin.x.0 / scale), px(b.origin.y.0 / scale)),
                gpui::size(px(b.size.width.0 / scale), px(b.size.height.0 / scale)),
            )
        };
        window
            .painted_quads()
            .iter()
            .map(|quad| {
                let bounds = points(quad.bounds);
                Quad {
                    bounds,
                    visible: bounds.intersect(&points(quad.content_mask.bounds)),
                    gradient: quad.background.as_solid().is_none(),
                }
            })
            .collect()
    })
}

#[gpui::test]
fn a_block_fills_its_parent(cx: &mut TestAppContext) {
    let (_, _, cx) = open(cx, false, LOADING_AFTER);
    let parent = cx.debug_bounds("parent").expect("the parent is laid out");
    let block = cx
        .debug_bounds("loading-block")
        .expect("the block is laid out");
    assert_eq!(block, parent);
}

#[gpui::test]
fn a_ghost_fills_its_parent_with_several_bars_and_no_tint_between_them(cx: &mut TestAppContext) {
    let (_, _, cx) = open(cx, true, LOADING_AFTER);
    let parent = cx.debug_bounds("parent").expect("the parent is laid out");
    let ghost = cx
        .debug_bounds("loading-ghost")
        .expect("the ghost is laid out");
    assert_eq!(ghost, parent);
    let bars: Vec<_> = quads(cx)
        .into_iter()
        .filter(|quad| !quad.gradient)
        .map(|quad| quad.bounds)
        .collect();
    assert!(bars.len() >= 6, "{} bars", bars.len());
    assert!(
        bars.iter()
            .all(|bar| bar.size.height < parent.size.height / 2.0),
        "a shape is as big as the ghost: {bars:?}"
    );
}

#[gpui::test]
fn the_ghosts_facts_are_cells_of_a_label_bar_over_a_value_bar(cx: &mut TestAppContext) {
    let (_, _, cx) = open(cx, true, LOADING_AFTER);
    let parent = cx.debug_bounds("parent").expect("the parent is laid out");
    let lower: Vec<_> = quads(cx)
        .into_iter()
        .filter(|quad| !quad.gradient && quad.bounds.origin.y > parent.center().y)
        .map(|quad| quad.bounds)
        .collect();
    let mut columns: Vec<i32> = lower
        .iter()
        .map(|bar| f32::from(bar.origin.x).round() as i32)
        .collect();
    columns.sort_unstable();
    columns.dedup();
    assert_eq!(columns.len(), 3, "three cells side by side: {lower:?}");
    for column in columns {
        let mut cell: Vec<_> = lower
            .iter()
            .filter(|bar| f32::from(bar.origin.x).round() as i32 == column)
            .collect();
        cell.sort_by(|a, b| a.origin.y.partial_cmp(&b.origin.y).expect("finite"));
        assert_eq!(cell.len(), 2, "a label bar over a value bar: {cell:?}");
        assert!(
            cell[0].size.width < cell[1].size.width,
            "the label bar is shorter than the value bar: {cell:?}"
        );
    }
}

#[gpui::test]
fn the_ghosts_shimmer_stays_inside_its_bars(cx: &mut TestAppContext) {
    let (_, _, cx) = open(cx, true, MID_SWEEP);
    let all = quads(cx);
    let bars: Vec<_> = all
        .iter()
        .filter(|q| !q.gradient)
        .map(|q| q.bounds)
        .collect();
    let bands: Vec<_> = all
        .iter()
        .filter(|q| q.gradient)
        .map(|q| q.visible)
        .filter(|visible| visible.size.width > px(0.))
        .collect();
    assert!(!bands.is_empty(), "no shimmer at mid sweep");
    for band in bands {
        assert!(
            bars.iter().any(|bar| {
                let slack = px(0.01);
                bar.origin.x <= band.origin.x + slack
                    && bar.origin.y <= band.origin.y + slack
                    && band.bottom_right().x <= bar.bottom_right().x + slack
                    && band.bottom_right().y <= bar.bottom_right().y + slack
            }),
            "{band:?} lies outside every bar of {bars:?}"
        );
    }
}

#[gpui::test]
fn the_ghost_has_one_band_whose_position_is_the_same_in_every_bar(cx: &mut TestAppContext) {
    let (_, _, cx) = open(cx, true, MID_SWEEP);
    let mut edges: Vec<i32> = quads(cx)
        .into_iter()
        .filter(|quad| quad.gradient)
        .map(|quad| (f32::from(quad.bounds.origin.x) * 100.0).round() as i32)
        .collect();
    edges.sort_unstable();
    edges.dedup();
    // The band is two quads, one fading in and one fading out, whatever
    // the width of the bar that clips them.
    assert_eq!(edges.len(), 2, "the bands stand at {edges:?}");
}

/// 600 ms into the shimmer.
const MID_SWEEP: Duration = Duration::from_millis(750);
